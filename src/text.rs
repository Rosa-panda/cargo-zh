//! 文字模式：一边原样转发，一边按行查词典。
//! cargo 自己的提示（Compiling、could not compile…）、程序崩溃信息、测试结果都走这里。

use std::borrow::Cow;
use std::io::{self, Read, Write};

use crate::dict::Dict;
use crate::term::{self, Out};

pub struct TextRelay<'d> {
    out: Out,
    /// None 表示只转发不翻译（cargo run 时你自己程序的 stdout）。
    dict: Option<&'d Dict<'d>>,
    color: bool,
    /// 当前这一行已经收到的部分。
    line: Vec<u8>,
    /// 输出断了（比如被 | head 截断）以后只收不写，免得 cargo 写不出去卡死。
    out_ok: bool,
}

impl<'d> TextRelay<'d> {
    pub fn new(out: Out, dict: Option<&'d Dict<'d>>, color: bool) -> Self {
        TextRelay {
            out,
            dict,
            color,
            line: Vec::new(),
            out_ok: true,
        }
    }

    /// 收到一段字节：立刻原样转发（半行也转发，程序等你输入时的提示不会卡住），
    /// 每凑齐一行就查一次词典。
    pub fn feed(&mut self, mut bytes: &[u8]) {
        while let Some(pos) = bytes.iter().position(|&b| b == b'\n') {
            let (head, tail) = bytes.split_at(pos + 1);
            self.line.extend_from_slice(head);
            self.emit(head, true);
            self.line.clear();
            bytes = tail;
        }
        if !bytes.is_empty() {
            self.line.extend_from_slice(bytes);
            self.emit(bytes, false);
        }
    }

    /// 输入结束。最后一行没有换行符时，先补一个换行再写中文。
    pub fn finish(&mut self) {
        if self.out_ok && self.translation().is_some() {
            let mut out = self.out.lock();
            let _ = writeln!(out);
            let _ = self.write_translation(&mut out);
            let _ = out.flush();
        }
        self.line.clear();
    }

    fn emit(&mut self, bytes: &[u8], line_done: bool) {
        if !self.out_ok {
            return;
        }
        let mut out = self.out.lock();
        let mut result = term::write_raw(&mut out, bytes);
        if result.is_ok() && line_done {
            result = self.write_translation(&mut out);
        }
        if result.is_ok() {
            result = out.flush();
        }
        self.out_ok = result.is_ok();
    }

    fn write_translation(&self, out: &mut dyn Write) -> io::Result<()> {
        match self.translation() {
            Some((plain, pos, chinese)) => {
                // 一边收一边转发，还不知道下一行是什么
                term::write_translation(out, &plain, pos, &chinese, self.color, None)
            }
            None => Ok(()),
        }
    }

    /// 当前这一行的翻译：(纯文字, 英文位置, 中文)。源代码行不翻译。
    fn translation(&self) -> Option<(String, usize, Cow<'d, str>)> {
        let dict = self.dict?;
        let plain = term::plain_text(&self.line);
        if term::is_source_line(&plain) {
            return None;
        }
        let (pos, chinese) = dict.phrase(&plain)?;
        Some((plain, pos, chinese))
    }
}

/// 从 from 读到结束，全部交给 relay。
pub fn relay(mut from: impl Read, mut relay: TextRelay) {
    let mut buf = [0u8; 8192];
    loop {
        match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => relay.feed(&buf[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    relay.finish();
}
