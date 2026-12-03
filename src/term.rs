//! 终端输出：去掉颜色码、认出源代码行、把中文对齐写在英文下面。

use std::io::{self, Write};

/// 被翻译的英文在一行里太靠右时，中文就不再对齐到它下面（中文一个字占两格，太靠右会折行）。
const MAX_ALIGN_COLUMN: usize = 40;

/// 往哪里写。每写一行就锁一次，免得两个线程的输出在一行中间搅在一起。
#[derive(Clone, Copy)]
pub enum Out {
    Stdout,
    Stderr,
}

impl Out {
    pub fn lock(self) -> Box<dyn Write> {
        match self {
            Out::Stdout => Box::new(io::stdout().lock()),
            Out::Stderr => Box::new(io::stderr().lock()),
        }
    }
}

/// 原样写出字节。Windows 控制台只收合法的 UTF-8，碰到乱码就退一步，把坏字节换成 � 再写。
pub fn write_raw(to: &mut dyn Write, bytes: &[u8]) -> io::Result<()> {
    match to.write_all(bytes) {
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            to.write_all(String::from_utf8_lossy(bytes).as_bytes())
        }
        other => other,
    }
}

/// 把一行字节转成去掉颜色码、去掉行尾换行的纯文字，用来查词典和算对齐位置。
pub fn plain_text(line: &[u8]) -> String {
    let text = String::from_utf8_lossy(line);
    strip_ansi(text.trim_end_matches(['\n', '\r']))
}

/// 去掉终端控制码：ESC [ ... 字母（颜色）和 ESC ] ... BEL/ESC \（超链接）。
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        match chars.peek() {
            Some('[') => {
                chars.next();
                // 一直跳到结束字母（@ 到 ~ 之间的字符）
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            Some(']') => {
                chars.next();
                while let Some(c) = chars.next() {
                    if c == '\x07' {
                        break;
                    }
                    if c == '\x1b' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// 是不是报错里引用的源代码行：开头是空格、行号，然后是竖线 |。这是你写的代码，不翻译。
pub fn is_source_line(plain: &str) -> bool {
    let rest = plain.trim_start();
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    digits > 0 && rest[digits..].trim_start().starts_with('|')
}

/// 在 plain 这一行下面写一行中文，对齐到 byte_pos（被翻译的英文所在的位置）。
/// 行首的缩进和 cargo 的 | 竖线照抄，这样中文看起来还在同一个报错框里。
///
/// next 是下一行的纯文字（知道的话）。好几个标注用竖线连在一起时，中文插在中间会把竖线截断，
/// 所以要照着下一行把还要往下连的竖线补上。
pub fn write_translation(
    to: &mut dyn Write,
    plain: &str,
    byte_pos: usize,
    chinese: &str,
    color: bool,
    next: Option<&str>,
) -> io::Result<()> {
    let indent = plain.len() - plain.trim_start_matches(' ').len();
    let has_gutter = plain[indent..].starts_with('|');
    let gutter_end = indent + usize::from(has_gutter);

    let column = plain[..byte_pos.min(plain.len())].chars().count();
    let target = if column <= MAX_ALIGN_COLUMN {
        column.max(gutter_end)
    } else {
        gutter_end + 2
    };

    // 下一行是源代码的话，里面的 | 是代码（比如闭包），不是连线
    let current: Vec<char> = plain.chars().collect();
    let below: Vec<char> = match next {
        Some(next) if !is_source_line(next) => next.chars().collect(),
        _ => Vec::new(),
    };
    let mut prefix = String::new();
    let mut last_is_bar = false;
    for col in 0..target {
        let here = current.get(col).copied();
        let under = below.get(col).copied();
        // 这一列要画竖线：它是行首的竖线；或者下一行这里是竖线；
        // 或者这一行这里是竖线、下一行这里还有字（竖线一直连到那句标注）
        let bar = (has_gutter && col == indent)
            || under == Some('|')
            || (here == Some('|') && under.is_some_and(|c| c != ' '));
        if !bar {
            prefix.push(' ');
        } else if color {
            prefix.push_str("\x1b[1;94m|\x1b[0m");
        } else {
            prefix.push('|');
        }
        last_is_bar = bar;
    }
    // 竖线和 └─ 之间至少空一格，不然挤在一起看不清
    if last_is_bar {
        prefix.push(' ');
    }

    if color {
        writeln!(to, "{prefix}\x1b[1;36m└─ {chinese}\x1b[0m")
    } else {
        writeln!(to, "{prefix}└─ {chinese}")
    }
}

/// Windows 老式控制台默认不认颜色码，需要手动打开；新终端和其他系统什么都不用做。
#[cfg(windows)]
pub fn enable_ansi_colors() {
    type Handle = *mut std::ffi::c_void;
    unsafe extern "system" {
        fn GetStdHandle(id: u32) -> Handle;
        fn GetConsoleMode(handle: Handle, mode: *mut u32) -> i32;
        fn SetConsoleMode(handle: Handle, mode: u32) -> i32;
    }
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;

    for id in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY：只是查询和设置当前控制台的模式，句柄来自系统，失败了就什么也不做
        unsafe {
            let handle = GetStdHandle(id);
            let mut mode = 0;
            if GetConsoleMode(handle, &mut mode) != 0 {
                SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn enable_ansi_colors() {}
