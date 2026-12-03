//! JSON 模式：让 cargo 用 --message-format=json 把编译器报错交过来。
//!
//! 每条报错都带着结构：标题、错误编号、每个标注、每条 help/note。
//! 翻译只对这些地方下手，不会误伤源代码；句子在词典里查不到时，还能按错误编号兜底。
//! 显示的仍然是编译器原本排好版的那段文字（rendered），只是在对应的行下面插入中文。

use std::borrow::Cow;
use std::io::{self, Read, Write};

use serde::Deserialize;

use crate::dict::Dict;
use crate::term::{self, Out};
use crate::text::TextRelay;

/// 先只读 reason，判断是哪种消息。
#[derive(Deserialize)]
struct Probe {
    reason: String,
}

#[derive(Deserialize)]
struct CompilerMessage {
    message: Diagnostic,
}

/// 编译器的一条报错（或者报错下面的一条 help/note）。
#[derive(Deserialize)]
struct Diagnostic {
    /// 标题，比如 "borrow of moved value: `s`"
    message: String,
    /// 错误编号（E0382）或 lint 名字（unused_variables）
    code: Option<Code>,
    #[serde(default)]
    spans: Vec<Span>,
    #[serde(default)]
    children: Vec<Diagnostic>,
    /// 编译器排好版的完整文字，平时在终端里看到的就是它
    rendered: Option<String>,
}

#[derive(Deserialize)]
struct Code {
    code: String,
}

#[derive(Deserialize)]
struct Span {
    /// 代码下面 ^^^ 旁边的那句话，比如 "value moved here"
    label: Option<String>,
}

/// 读 cargo 的输出（stdout 和 stderr 合在同一根管子里，顺序和 cargo 写出来的完全一致）。
///
/// 编译阶段：JSON 行是编译器报错，排好版写到 stderr；其他行是 cargo 自己的提示，交给 building。
/// 编译结束（build-finished）以后：是你的程序或测试自己的输出，交给 after_build。
pub fn relay(
    mut from: impl Read,
    dict: &Dict,
    color: bool,
    mut building: TextRelay,
    mut after_build: TextRelay,
) {
    let mut buf = [0u8; 8192];
    let mut line: Vec<u8> = Vec::new();
    let mut in_build = true;

    loop {
        let n = match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        let mut rest = &buf[..n];
        while in_build && let Some(pos) = rest.iter().position(|&b| b == b'\n') {
            line.extend_from_slice(&rest[..=pos]);
            rest = &rest[pos + 1..];
            in_build = handle_line(&line, dict, color, &mut building);
            line.clear();
        }
        if in_build {
            line.extend_from_slice(rest);
        } else {
            after_build.feed(rest);
        }
    }

    if !line.is_empty() {
        handle_line(&line, dict, color, &mut building);
    }
    building.finish();
    after_build.finish();
}

/// 处理编译阶段的一整行。返回 false 表示编译阶段结束了。
fn handle_line(line: &[u8], dict: &Dict, color: bool, building: &mut TextRelay) -> bool {
    // cargo 的 JSON 一定以 { 开头；不是的话就是 cargo 自己的提示（Compiling、Finished…）
    let Some(probe) = line
        .starts_with(b"{")
        .then(|| serde_json::from_slice::<Probe>(line).ok())
        .flatten()
    else {
        building.feed(line);
        return true;
    };
    match probe.reason.as_str() {
        "compiler-message" => {
            if let Ok(msg) = serde_json::from_slice::<CompilerMessage>(line) {
                let mut out = Out::Stderr.lock();
                let _ = render(&msg.message, dict, color, &mut out);
                let _ = out.flush();
            }
            true
        }
        "build-finished" => false,
        // compiler-artifact 之类是给工具看的，平时 cargo 也不显示
        _ => true,
    }
}

/// 照编译器排好的版式输出这条报错，在标题、标注、help/note 的下面插入中文。
fn render(diag: &Diagnostic, dict: &Dict, color: bool, out: &mut dyn Write) -> io::Result<()> {
    let Some(rendered) = diag.rendered.as_deref() else {
        return Ok(());
    };
    let headline = headline_translation(diag, dict);
    let mut pieces = Vec::new();
    collect_pieces(diag, dict, &mut pieces);

    let lines: Vec<&str> = rendered.split_inclusive('\n').collect();
    let plains: Vec<String> = lines.iter().map(|l| term::plain_text(l.as_bytes())).collect();

    for (i, line) in lines.iter().enumerate() {
        term::write_raw(out, line.as_bytes())?;
        let plain = &plains[i];
        if term::is_source_line(plain) {
            continue;
        }
        let hit = if i == 0 {
            // 第一行是标题；中文对齐到标题的英文句子下面
            headline
                .as_deref()
                .map(|chinese| (plain.find(first_line(&diag.message)).unwrap_or(0), chinese))
        } else {
            best_piece(plain, &pieces)
        };
        if let Some((pos, chinese)) = hit {
            if !line.ends_with('\n') {
                writeln!(out)?;
            }
            let next = plains.get(i + 1).map(String::as_str);
            term::write_translation(out, plain, pos, chinese, color, next)?;
        }
    }
    Ok(())
}

/// 标题的翻译：先按句子查词典（更具体），查不到再按错误编号查（覆盖面更广）。
fn headline_translation<'a>(diag: &Diagnostic, dict: &Dict<'a>) -> Option<Cow<'a, str>> {
    dict.phrase(&diag.message)
        .map(|(_, chinese)| chinese)
        .or_else(|| {
            let code = diag.code.as_ref()?;
            dict.code(&code.code).map(Cow::Borrowed)
        })
}

/// 收集这条报错里能翻译的小句子：每个标注、每条 help/note（包括它们自己的标注）。
fn collect_pieces<'m, 'a>(
    diag: &'m Diagnostic,
    dict: &Dict<'a>,
    pieces: &mut Vec<(&'m str, Cow<'a, str>)>,
) {
    for span in &diag.spans {
        if let Some(label) = span.label.as_deref()
            && !label.is_empty()
            && let Some((_, chinese)) = dict.phrase(label)
        {
            pieces.push((label, chinese));
        }
    }
    for child in &diag.children {
        let first = first_line(&child.message);
        if !first.is_empty()
            && let Some((_, chinese)) = dict.phrase(first)
        {
            pieces.push((first, chinese));
        }
        collect_pieces(child, dict, pieces);
    }
}

/// 这一行里出现了哪个小句子；出现了好几个就取最长的那个（最具体）。
/// 返回 (它在这一行里的字节位置, 中文)。
fn best_piece<'p>(plain: &str, pieces: &'p [(&'p str, Cow<'p, str>)]) -> Option<(usize, &'p str)> {
    pieces
        .iter()
        .filter_map(|(english, chinese)| {
            plain
                .find(english)
                .map(|pos| (english.len(), pos, chinese.as_ref()))
        })
        .max_by_key(|&(len, _, _)| len)
        .map(|(_, pos, chinese)| (pos, chinese))
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or("")
}
