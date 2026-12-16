//! 词典：两本，都在编译时打包进程序。
//! - dict.txt：英文片段=中文，按句子内容查；
//! - codes.txt：错误编号或 lint 名字=中文（E0382=…、unused_variables=…），句子查不到时按编号兜底。

use std::borrow::Cow;
use std::collections::HashMap;
use std::env;
use std::fs;

const BUILTIN_PHRASES: &str = include_str!("../dict.txt");
const BUILTIN_CODES: &str = include_str!("../codes.txt");

/// 想换成自己的词典文件，就把这两个环境变量设成文件路径。
pub const PHRASES_ENV: &str = "CARGO_ZH_DICT";
pub const CODES_ENV: &str = "CARGO_ZH_CODES";

/// 两本词典的原文。词条都是从这里借出去的，所以它要活得比 Dict 久。
pub struct DictTexts {
    phrases: Cow<'static, str>,
    codes: Cow<'static, str>,
}

impl DictTexts {
    pub fn load() -> Self {
        DictTexts {
            phrases: load_text(PHRASES_ENV, BUILTIN_PHRASES),
            codes: load_text(CODES_ENV, BUILTIN_CODES),
        }
    }

    pub fn parse(&self) -> Dict<'_> {
        Dict {
            phrases: parse_pairs(&self.phrases)
                .into_iter()
                .map(|(english, chinese)| Phrase {
                    english,
                    chinese,
                    literals: english.contains("{1}").then(|| split_pattern(english)),
                })
                .collect(),
            codes: parse_pairs(&self.codes).into_iter().collect(),
        }
    }
}

pub struct Dict<'a> {
    /// 保持文件里的顺序：从上往下找，越具体的条目越靠前。
    phrases: Vec<Phrase<'a>>,
    codes: HashMap<&'a str, &'a str>,
}

struct Phrase<'a> {
    english: &'a str,
    chinese: &'a str,
    /// 带占位符的英文在加载字典时拆一次，不在每条诊断里重复拆。
    literals: Option<Vec<&'a str>>,
}

impl<'a> Dict<'a> {
    /// 在一段英文里找第一条对得上的词条，返回 (英文在这段文字里的字节位置, 中文)。
    ///
    /// 词条的英文里可以写占位符 {1} {2} …，代表会变的部分（变量名、类型名）；
    /// 中文里同样的占位符会被换成英文里对应位置的那段文字。
    pub fn phrase(&self, text: &str) -> Option<(usize, Cow<'a, str>)> {
        self.phrases.iter().find_map(|entry| {
            if let Some(literals) = &entry.literals {
                let (pos, captures) = match_pattern(literals, text)?;
                Some((pos, Cow::Owned(fill(entry.chinese, &captures))))
            } else {
                text.find(entry.english)
                    .map(|pos| (pos, Cow::Borrowed(entry.chinese)))
            }
        })
    }

    /// 按错误编号（E0382）或 lint 名字（unused_variables、clippy::needless_return）查中文。
    pub fn code(&self, code: &str) -> Option<&'a str> {
        self.codes.get(code).copied()
    }
}

/// 把英文按连续的 {1} {2} … 拆成固定文字，保留原有匹配规则。
fn split_pattern(mut rest: &str) -> Vec<&str> {
    let mut literals = Vec::new();
    let mut n = 1;
    loop {
        let token = format!("{{{n}}}");
        let Some((literal, tail)) = rest.split_once(&token) else {
            break;
        };
        literals.push(literal);
        rest = tail;
        n += 1;
    }
    literals.push(rest);
    literals
}

/// 按带占位符的英文去匹配；返回第一个匹配的位置和捕获的片段。
fn match_pattern<'t>(literals: &[&str], text: &'t str) -> Option<(usize, Vec<&'t str>)> {
    let first = literals[0];
    if first.is_empty() {
        return None;
    }
    // 第一段文字可能出现好几次，从每一处开始都试一遍
    text.match_indices(first)
        .find_map(|(start, _)| match_from(literals, text, start).map(|caps| (start, caps)))
}

/// 从 start 开始，按顺序找后面每一段固定文字，夹在中间的就是占位符匹配到的内容。
fn match_from<'t>(literals: &[&str], text: &'t str, start: usize) -> Option<Vec<&'t str>> {
    let mut cursor = start + literals[0].len();
    let mut captures = Vec::new();
    for (i, literal) in literals.iter().enumerate().skip(1) {
        let captured = if literal.is_empty() {
            // 占位符在最后：后面的全部都算
            &text[cursor..]
        } else {
            let offset = text[cursor..].find(literal)?;
            &text[cursor..cursor + offset]
        };
        // 夹在一对反引号里的是名字或类型，里面不会再有反引号；有的话说明对错位置了
        let quoted = literals[i - 1].ends_with('`') && literal.starts_with('`');
        if captured.is_empty() || (quoted && captured.contains('`')) {
            return None;
        }
        captures.push(captured);
        cursor += captured.len() + literal.len();
    }
    Some(captures)
}

/// 把中文里的 {1} {2} … 换成匹配到的文字。编译器写的 {integer}、{float} 顺便换成中文。
fn fill(chinese: &str, captures: &[&str]) -> String {
    let mut out = chinese.to_string();
    for (i, captured) in captures.iter().enumerate() {
        let captured = captured
            .replace("{integer}", "整数")
            .replace("{float}", "小数");
        out = out.replace(&format!("{{{}}}", i + 1), &captured);
    }
    out
}

/// 设了环境变量就读那个文件，读不到就提示一句，退回内置词典。
fn load_text(var: &str, builtin: &'static str) -> Cow<'static, str> {
    let Some(path) = env::var_os(var) else {
        return Cow::Borrowed(builtin);
    };
    match fs::read_to_string(&path) {
        Ok(text) => Cow::Owned(text),
        Err(e) => {
            eprintln!(
                "cargo-zh：读不到词典 {}（{e}），改用内置词典",
                path.to_string_lossy()
            );
            Cow::Borrowed(builtin)
        }
    }
}

/// 每行切成 (英文, 中文)。空行、# 开头的注释行、没有 = 的行都跳过。
/// 只在第一个 = 处切，所以英文里不能有 =，中文里可以有。
fn parse_pairs(text: &str) -> Vec<(&str, &str)> {
    let mut pairs = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((english, chinese)) = line.split_once('=')
            && !english.is_empty()
        {
            pairs.push((english, chinese));
        }
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 词典是"从上往下找，用第一条对上的"，所以前面的条目可能把后面的挡住，让它永远用不上。
    /// 这里把每条词条自己的英文拿去查词典，查到的必须是它自己的中文。
    /// 往 dict.txt 里加了词条以后，运行 cargo test 检查一遍。
    #[test]
    fn no_entry_is_shadowed() {
        let texts = DictTexts {
            phrases: Cow::Borrowed(BUILTIN_PHRASES),
            codes: Cow::Borrowed(BUILTIN_CODES),
        };
        let dict = texts.parse();
        // 占位符 {1} {2} … 换成 X1 X2 …，当作一句真实的报错
        let sample = |text: &str| {
            (1..=9).fold(text.to_string(), |text, n| {
                text.replace(&format!("{{{n}}}"), &format!("X{n}"))
            })
        };

        let shadowed: Vec<&str> = dict
            .phrases
            .iter()
            .filter(|entry| {
                let found = dict.phrase(&sample(entry.english)).map(|(_, found)| found);
                found.as_deref() != Some(sample(entry.chinese).as_str())
            })
            .map(|entry| entry.english)
            .collect();
        assert!(
            shadowed.is_empty(),
            "这些词条被前面的条目挡住了（或者重复了），要把它们往前挪：{shadowed:#?}"
        );
    }
    #[test]
    fn prepared_patterns_keep_rule_order_and_capture_behavior() {
        let texts = DictTexts {
            phrases: Cow::Borrowed(
                "expected `{1}`, found `{2}`=要 {1}，得到 {2}\nexpected=回退\ntrailing: {1}=补充 {1}",
            ),
            codes: Cow::Borrowed(""),
        };
        let dict = texts.parse();
        let text = "前缀 expected ``, found `z`; expected `数据`, found `{integer}`";
        let (at, translation) = dict.phrase(text).unwrap();
        assert!(text[at..].starts_with("expected `数据`"));
        assert_eq!(translation, "要 数据，得到 整数");
        assert_eq!(dict.phrase("expected only").unwrap().1, "回退");
        assert_eq!(
            dict.phrase("trailing: 更多 文字").unwrap().1,
            "补充 更多 文字"
        );
        assert!(dict.phrase("trailing: ").is_none());
    }
}
