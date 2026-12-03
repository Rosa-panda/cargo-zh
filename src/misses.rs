//! 记下没翻译出来的句子，方便以后往词典里补。
//!
//! 只写在你自己电脑上的一个文件里（主目录下的 .cargo-zh/untranslated.txt），不会发到任何地方。
//! 记的是句子的"样子"：反引号里的名字（变量名、类型名）换成 `…`，数字换成 N。
//! 这样同一种句子只记一次，你代码里的名字也不会被记进去。
//! 不想记，就把环境变量 CARGO_ZH_NO_LOG 设成任意值。

use std::collections::HashSet;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// 设了这个环境变量就不记。
pub const OFF_ENV: &str = "CARGO_ZH_NO_LOG";

/// 文件最多记这么多行，免得越长越大。
const MAX_LINES: usize = 2000;
/// 太长的句子多半是一长串类型名，不记。
const MAX_SENTENCE_CHARS: usize = 300;

const HEADER: &str = "\
# cargo-zh 没翻译出来的句子。每行：种类<Tab>错误编号<Tab>句子（名字换成了 `…`，数字换成了 N）
# 这个文件只在你自己的电脑上，可以随时删掉。往词典 dict.txt 里补上以后，删掉对应的行就行。";

pub struct Misses {
    /// 记到哪个文件；None 表示不记（关掉了，或者找不到主目录）。
    path: Option<PathBuf>,
    /// 文件里已经有的行。第一次要记的时候才去读文件。
    known: Option<HashSet<String>>,
}

impl Misses {
    pub fn new() -> Self {
        Misses {
            path: log_path(),
            known: None,
        }
    }

    /// 记一句没翻译出来的英文。kind 是它在报错里的位置（标题、标注、说明），code 是错误编号。
    pub fn record(&mut self, kind: &str, code: Option<&str>, english: &str) {
        let Some(path) = &self.path else {
            return;
        };
        let shape = sentence_shape(english);
        // 去掉名字以后一个英文字母都不剩，或者中间没有空格（只有一个词），
        // 说明它只是个类型名（比如 `i32`、Point），不需要翻译
        if !shape.chars().any(|c| c.is_ascii_alphabetic())
            || !shape.contains(' ')
            || shape.chars().count() > MAX_SENTENCE_CHARS
        {
            return;
        }
        let line = format!("{kind}\t{}\t{shape}", code.unwrap_or(""));

        let known = self.known.get_or_insert_with(|| {
            fs::read_to_string(path)
                .map(|text| text.lines().map(String::from).collect())
                .unwrap_or_default()
        });
        if known.len() >= MAX_LINES || known.contains(&line) {
            return;
        }
        // 写不进去就算了：记笔记不能耽误正事
        let _ = append(path, known.is_empty(), &line);
        known.insert(line);
    }
}

/// 记录文件的位置，给用法说明里显示用。
pub fn describe_path() -> String {
    match log_path() {
        Some(path) => path.to_string_lossy().into_owned(),
        None => "（现在是关掉的）".to_string(),
    }
}

fn log_path() -> Option<PathBuf> {
    if env::var_os(OFF_ENV).is_some() {
        return None;
    }
    Some(env::home_dir()?.join(".cargo-zh").join("untranslated.txt"))
}

/// 在文件末尾加一行。文件还是空的（或者还没有）就先写上开头的说明。
fn append(path: &Path, first_time: bool, line: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    if first_time {
        writeln!(file, "{HEADER}")?;
    }
    writeln!(file, "{line}")
}

/// 句子的"样子"：反引号里的内容换成 …，连续的数字换成 N。
/// 比如 "cannot find value `count` in this scope" → "cannot find value `…` in this scope"。
fn sentence_shape(english: &str) -> String {
    let mut shape = String::with_capacity(english.len());
    let mut in_quote = false;
    let mut in_number = false;
    for c in english.chars() {
        if c == '`' {
            if in_quote {
                shape.push('…');
            }
            in_quote = !in_quote;
            shape.push('`');
            in_number = false;
        } else if in_quote {
            // 名字不记
        } else if c.is_ascii_digit() {
            if !in_number {
                shape.push('N');
            }
            in_number = true;
        } else {
            shape.push(c);
            in_number = false;
        }
    }
    shape
}
