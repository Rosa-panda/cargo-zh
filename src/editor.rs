//! 编辑器模式（cargo zh-check）：让 VS Code 这类编辑器里的报错也带中文。
//!
//! 编辑器（rust-analyzer）每次保存都会在后台运行 cargo check --message-format=json，
//! 从 stdout 一行一行读 JSON，再显示成波浪线和鼠标悬停时的提示。
//! 这里夹在中间：读到"编译器报错"的那种 JSON，就往里面的文字后面加上中文，再写回 stdout。
//!
//! 最要紧的是不能把 JSON 弄坏，不然编辑器里就什么报错都没有了。所以：
//! - 只改几处文字（标题、标注、help/note、排好版的全文），其他内容连顺序都不变；
//! - 不是报错的行、读不懂的行、没有一句能翻译的行，一律原样放行。

use std::io::{BufRead, BufReader, Read, Write};

use serde::Deserialize;
use serde_json::Value;

use crate::dict::Dict;
use crate::json::{self, Diagnostic, Translated};
use crate::misses::Misses;

/// 中文接在英文后面的两种样子，看编辑器把这段文字显示在哪里。
#[derive(Clone, Copy)]
enum Style {
    /// 另起一行：`英文` 换行 `└─ 中文`。用在悬停提示的正文里。
    NewLine,
    /// 接在同一行：`英文（中文）`。用在只占一行的地方（"相关位置"列表、快速修复的菜单）。
    SameLine,
}

/// 从 from 一行一行读 cargo 的 JSON 输出，加上中文后写到 out。
/// color 表示排好版的全文里带不带颜色码（由 --message-format 决定）。
pub fn relay(from: impl Read, dict: &Dict, color: bool, mut out: impl Write) {
    let mut reader = BufReader::new(from);
    let mut misses = Misses::new();
    let mut line = Vec::new();
    let mut out_ok = true;
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        // 对方不读了（编辑器取消了这次检查）：只收不写，让 cargo 能正常结束
        if !out_ok {
            continue;
        }
        let translated = translate_line(&line, dict, color, &mut misses);
        let bytes = translated.as_deref().unwrap_or(&line);
        // 每行都立刻送出去，编辑器才能一边检查一边显示
        out_ok = out.write_all(bytes).and_then(|()| out.flush()).is_ok();
    }
}

/// 这一行是编译器报错、并且里面有能翻译的句子，就返回加好中文的新行；否则返回 None（原样放行）。
fn translate_line(line: &[u8], dict: &Dict, color: bool, misses: &mut Misses) -> Option<Vec<u8>> {
    if !line.starts_with(b"{") {
        return None;
    }
    let mut value: Value = serde_json::from_slice(line).ok()?;
    if value.get("reason")?.as_str()? != "compiler-message" {
        return None;
    }
    if !translate_diagnostic(value.get_mut("message")?, dict, color, misses) {
        return None;
    }
    let mut bytes = serde_json::to_vec(&value).ok()?;
    // 行尾的换行照原样接回去
    bytes.extend_from_slice(&line[line.trim_ascii_end().len()..]);
    Some(bytes)
}

/// 往一条报错（JSON 里的 message 那一块）的文字里加中文。一句都没加就返回 false。
///
/// 每处文字用哪种样子，是照着 rust-analyzer 怎么显示它来定的：
/// - 标题、主标注（^^^ 旁边那句）、不带位置的 help/note：拼在一起成为悬停提示的正文 → 另起一行
/// - 次要标注（--- 旁边那句）、带位置的 help/note：列在"相关位置"里，后者还会成为
///   快速修复菜单里的一项，都只占一行 → 接在同一行
fn translate_diagnostic(value: &mut Value, dict: &Dict, color: bool, misses: &mut Misses) -> bool {
    // 先按结构读出来、查好中文、排好全文，最后才动手改；一改英文原句就变了，顺序不能反
    let Ok(diag) = Diagnostic::deserialize(&*value) else {
        return false;
    };
    let translated = json::translate(&diag, dict, misses);
    if translated.is_empty() {
        return false;
    }
    let mut rendered = Vec::new();
    let rendered = json::render(&diag, &translated, color, &mut rendered)
        .ok()
        .and_then(|()| String::from_utf8(rendered).ok())
        .filter(|text| !text.is_empty());

    if let Some(chinese) = translated.headline.as_deref()
        && let Some(Value::String(message)) = value.get_mut("message")
    {
        annotate(message, chinese, Style::NewLine);
    }
    for span in array_mut(value, "spans") {
        let primary = span.get("is_primary").and_then(Value::as_bool) == Some(true);
        let style = if primary { Style::NewLine } else { Style::SameLine };
        annotate_piece(span.get_mut("label"), &translated, style);
    }
    for child in array_mut(value, "children") {
        let has_position = child
            .get("spans")
            .and_then(Value::as_array)
            .is_some_and(|spans| !spans.is_empty());
        let style = if has_position { Style::SameLine } else { Style::NewLine };
        annotate_piece(child.get_mut("message"), &translated, style);
    }
    if let Some(rendered) = rendered
        && let Some(slot @ Value::String(_)) = value.get_mut("rendered")
    {
        *slot = Value::String(rendered);
    }
    true
}

/// 取出 JSON 对象里的一个数组，准备逐个修改；没有就当成空的。
fn array_mut<'v>(value: &'v mut Value, key: &str) -> impl Iterator<Item = &'v mut Value> {
    value
        .get_mut(key)
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
}

/// slot 是一个标注或一条 help/note 的文字；它的第一行查得到中文就加上。
fn annotate_piece(slot: Option<&mut Value>, translated: &Translated, style: Style) {
    if let Some(Value::String(text)) = slot
        && let Some(chinese) = translated.piece(json::first_line(text))
    {
        annotate(text, chinese, style);
    }
}

/// 在 text 的第一行后面加上中文。后面还有别的行的话，原样留在中文之后。
fn annotate(text: &mut String, chinese: &str, style: Style) {
    let first_line_end = text.find(['\r', '\n']).unwrap_or(text.len());
    let addition = match style {
        Style::NewLine => format!("\n└─ {chinese}"),
        Style::SameLine => format!("（{chinese}）"),
    };
    text.insert_str(first_line_end, &addition);
}
