//! cargo-zh：运行 cargo，并在英文报错下面补上中文解释。
//!
//! 装好以后的用法：cargo zh build / cargo zh run / cargo zh test ……
//! zh 后面的参数会原样交给 cargo。
//!
//! 编译类的命令（build、check、run、test、clippy…）会让 cargo 用 JSON 交出编译器报错，
//! 按报错的结构和错误编号来翻译；其他命令和 cargo 自己的提示按句子逐行翻译。

mod dict;
mod json;
mod term;
mod text;

use std::env;
use std::ffi::OsString;
use std::io::{self, IsTerminal};
use std::process::{self, Command, ExitStatus, Stdio};

use dict::{Dict, DictTexts};
use term::Out;
use text::TextRelay;

/// 支持 --message-format 的子命令（含简写）。
const JSON_SUBCOMMANDS: &[&str] = &[
    "build", "b", "check", "c", "run", "r", "test", "t", "bench", "clippy", "doc", "d", "rustc",
    "rustdoc",
];

/// cargo 的全局选项里，后面要跟一个值的那些（找子命令时要把值一起跳过）。
const GLOBAL_OPTIONS_WITH_VALUE: &[&str] = &["--color", "--config", "-Z", "-C"];

fn main() {
    let args = cargo_args();
    if args.is_empty() {
        print_usage();
        return;
    }

    let texts = DictTexts::load();
    let dict = texts.parse();
    process::exit(run_cargo(args, &dict));
}

/// 取出要交给 cargo 的参数。
/// 用 `cargo zh build` 运行时，cargo 会调用 `cargo-zh zh build`，所以开头的 "zh" 要去掉。
fn cargo_args() -> Vec<OsString> {
    let mut args: Vec<OsString> = env::args_os().skip(1).collect();
    if args.first().is_some_and(|a| a == "zh") {
        args.remove(0);
    }
    args
}

fn print_usage() {
    println!("cargo-zh：给 cargo 的英文报错加上中文解释");
    println!();
    println!("用法：");
    println!("  cargo zh build     编译");
    println!("  cargo zh run       编译并运行");
    println!("  cargo zh test      运行测试");
    println!("  cargo zh check     只检查，不生成程序");
    println!("  cargo zh clippy    更严格的代码检查");
    println!();
    println!("zh 后面可以接 cargo 的任何参数，会原样交给 cargo。");
    println!("自定义词典：把环境变量设成文件路径（每行一条：英文=中文）");
    println!("  {}   按句子翻译的词典", dict::PHRASES_ENV);
    println!("  {}  按错误编号翻译的词典", dict::CODES_ENV);
}

/// 启动 cargo，一边转发它的输出一边翻译，最后返回 cargo 的退出码。
fn run_cargo(mut args: Vec<OsString>, dict: &Dict) -> i32 {
    let color_err = want_color(io::stderr().is_terminal());
    let color_out = want_color(io::stdout().is_terminal());

    let subcommand = find_subcommand(&args);
    let sub_name = subcommand.as_ref().map_or("", |(_, name)| name.as_str());
    let is_test = sub_name == "test" || sub_name == "t";
    // 你自己指定了 --message-format，说明要的是机器读的输出，stdout 就不碰了
    let user_format = has_option(&args, "--message-format");
    let use_json = !user_format && JSON_SUBCOMMANDS.contains(&sub_name);

    if use_json && let Some((index, _)) = subcommand {
        let format = if color_err {
            "--message-format=json-diagnostic-rendered-ansi"
        } else {
            "--message-format=json"
        };
        args.insert(index + 1, format.into());
    }
    // 测试结果要经过我们转发，测试程序会以为不在终端里而关掉颜色，这里告诉它照样带颜色。
    // Windows 上的测试程序用控制台 API 上色，输出被转接后怎么都上不了色，就不加了。
    if cfg!(not(windows)) && is_test && !user_format && color_out {
        add_test_color(&mut args);
    }

    if color_err || color_out {
        term::enable_ansi_colors();
    }

    let result = if use_json {
        run_json_mode(&args, dict, color_err, color_out)
    } else {
        run_text_mode(&args, dict, color_err)
    };
    match result {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            eprintln!("cargo-zh：运行 cargo 失败（{e}）。检查一下 Rust 是否装好了。");
            1
        }
    }
}

/// 准备好要运行的 cargo 命令。
fn cargo_command(args: &[OsString], color: bool) -> Command {
    // 作为 cargo 子命令运行时，cargo 会通过 CARGO 告诉我们它自己在哪
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut cmd = Command::new(cargo);
    cmd.args(args);
    // cargo 发现输出不是终端时会关掉颜色，这里告诉它照样带颜色
    if color {
        cmd.env("CARGO_TERM_COLOR", "always");
    }
    cmd
}

/// JSON 模式：cargo 的 stdout 和 stderr 接进同一根管子，这样读到的顺序和 cargo 写的顺序完全一致。
/// 编译阶段的 JSON 和 cargo 的提示写到 stderr（和平时一样）；编译结束后，程序或测试的输出写到 stdout。
fn run_json_mode(
    args: &[OsString],
    dict: &Dict,
    color_err: bool,
    color_out: bool,
) -> io::Result<ExitStatus> {
    let (reader, writer) = io::pipe()?;
    let mut child = {
        let mut cmd = cargo_command(args, color_err);
        cmd.stdout(writer.try_clone()?).stderr(writer);
        cmd.spawn()?
        // cmd 在这里销毁，手里的管子写端随之关闭；不然 cargo 结束了也读不到结尾
    };
    json::relay(
        reader,
        dict,
        color_err,
        TextRelay::new(Out::Stderr, Some(dict), color_err),
        TextRelay::new(Out::Stdout, Some(dict), color_out),
    );
    child.wait()
}

/// 文字模式（其他命令，或者你自己指定了 --message-format）：只接管 stderr 逐行翻译，stdout 原样不动。
fn run_text_mode(args: &[OsString], dict: &Dict, color_err: bool) -> io::Result<ExitStatus> {
    let mut child = cargo_command(args, color_err)
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(stderr) = child.stderr.take() {
        text::relay(stderr, TextRelay::new(Out::Stderr, Some(dict), color_err));
    }
    child.wait()
}

/// 要不要带颜色：CARGO_TERM_COLOR 说了算；没说的话，是终端并且没设 NO_COLOR 就带。
fn want_color(is_terminal: bool) -> bool {
    match env::var("CARGO_TERM_COLOR").as_deref() {
        Ok("always") => true,
        Ok("never") => false,
        _ => is_terminal && env::var_os("NO_COLOR").is_none(),
    }
}

/// 找子命令：第一个不是选项的参数。返回 (它的位置, 名字)。
fn find_subcommand(args: &[OsString]) -> Option<(usize, String)> {
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].to_string_lossy();
        if arg == "--" {
            return None;
        }
        if GLOBAL_OPTIONS_WITH_VALUE.contains(&arg.as_ref()) {
            i += 2;
            continue;
        }
        // - 开头是选项，+ 开头是选工具链（比如 +nightly）
        if !arg.starts_with('-') && !arg.starts_with('+') {
            return Some((i, arg.into_owned()));
        }
        i += 1;
    }
    None
}

/// 在 -- 之前（也就是给 cargo 的参数里）有没有这个选项。
fn has_option(args: &[OsString], name: &str) -> bool {
    args.iter()
        .map(|a| a.to_string_lossy())
        .take_while(|a| a != "--")
        .any(|a| a == name || a.starts_with(&format!("{name}=")))
}

/// 给测试程序加上 --color=always（放在 -- 后面，那是交给测试程序的参数）。
/// 你自己已经给测试程序指定了 --color 就不加。
fn add_test_color(args: &mut Vec<OsString>) {
    match args.iter().position(|a| a == "--") {
        Some(dash) => {
            let user_set = args[dash + 1..]
                .iter()
                .any(|a| a.to_string_lossy().starts_with("--color"));
            if !user_set {
                args.insert(dash + 1, "--color=always".into());
            }
        }
        None => {
            args.push("--".into());
            args.push("--color=always".into());
        }
    }
}
