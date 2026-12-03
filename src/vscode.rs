//! `cargo zh vscode on / off`：打开或关掉"VS Code 里的报错也带中文"。
//!
//! 打开：往 VS Code 的用户设置（settings.json）里加两行，每行末尾都带着记号 `// cargo-zh：`。
//! 关掉：把带记号的行删掉。
//!
//! 除了这两行，设置文件里的其他内容一个字都不动，所以关掉以后，文件和打开之前一模一样。
//! 设置文件的样子认不出来、或者里面已经有同名的设置时，宁可不改，改成告诉你怎么手动加。

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// 我们加的每一行末尾都带这个记号；关掉时就是把带记号的行删掉。
const MARK: &str = "// cargo-zh：";

/// 要加的设置：(名字, 值, 说明)。
const SETTINGS: &[(&str, &str, &str)] = &[
    (
        "rust-analyzer.check.command",
        "zh-check",
        "保存后的报错带中文",
    ),
    (
        "rust-analyzer.runnables.command",
        "cargo-zh",
        "Run、Run Test 按钮带中文",
    ),
];

/// 运行 `cargo zh vscode ……`，返回退出码。
pub fn run(args: &[OsString]) -> i32 {
    let Some(path) = settings_path() else {
        println!("没找到 VS Code 的用户设置文件夹（只认正式版的 VS Code）。");
        print_manual();
        return 1;
    };
    let action = args.first().map(|a| a.to_string_lossy().into_owned());
    let result = match action.as_deref() {
        Some("on") => turn_on(&path),
        Some("off") => turn_off(&path),
        _ => show_status(&path),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            println!("读写 VS Code 的设置文件时出错：{e}");
            println!("  文件：{}", path.display());
            1
        }
    }
}

fn turn_on(path: &Path) -> io::Result<i32> {
    let old = match fs::read_to_string(path) {
        Ok(text) => text,
        // 还没有设置文件，就从一个空的开始
        Err(e) if e.kind() == io::ErrorKind::NotFound => "{\n}\n".to_string(),
        Err(e) => return Err(e),
    };
    // 先去掉以前加的，再重新加，这样连着打开两次也不会重复
    let cleaned = without_our_lines(&old);
    let Some((new, added, skipped)) = with_our_lines(&cleaned) else {
        println!("VS Code 设置文件的写法我认不出来，为了不弄坏它，没有改动。");
        println!("  文件：{}", path.display());
        print_manual();
        return Ok(1);
    };
    if new != old {
        write_safely(path, &new)?;
    }

    if added.is_empty() {
        println!("没有加任何设置。");
    } else {
        println!("已经打开：VS Code 里的报错会带中文。");
        println!("  设置文件：{}", path.display());
        println!("  加了这几行（行尾带 {MARK} 记号的就是）：");
        for line in &added {
            println!("  {}", line.trim_end());
        }
    }
    for name in &skipped {
        println!("你的设置里已经有 \"{name}\" 这一项，我没有动它。");
    }
    if !added.is_empty() {
        println!();
        println!("保存一下代码文件就能看到效果；没有变化的话，重新加载 VS Code 窗口。");
        println!("想关掉：cargo zh vscode off（把这几行删掉，设置文件恢复原样）");
    }
    Ok(0)
}

fn turn_off(path: &Path) -> io::Result<i32> {
    let old = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let new = without_our_lines(&old);
    if new == old {
        println!("没有找到 cargo-zh 加的设置，本来就是关着的。");
        return Ok(0);
    }
    write_safely(path, &new)?;
    println!("已经关掉：cargo-zh 加的设置都删掉了，其他设置没有动。");
    println!("  设置文件：{}", path.display());
    println!("想再打开：cargo zh vscode on");
    Ok(0)
}

fn show_status(path: &Path) -> io::Result<i32> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let ours = text.lines().filter(|line| is_our_line(line)).count();
    println!("VS Code 里的中文报错：{}", if ours > 0 { "开着" } else { "关着" });
    println!("  设置文件：{}", path.display());
    println!();
    println!("用法：");
    println!("  cargo zh vscode on    打开（往设置文件里加 {} 行）", SETTINGS.len());
    println!("  cargo zh vscode off   关掉（把加的行删掉，设置文件恢复原样）");
    Ok(0)
}

/// 别的编辑器、或者想自己动手时，告诉你要加什么。
fn print_manual() {
    println!("可以自己在编辑器的设置里加上这两项（rust-analyzer 的设置）：");
    for (name, value, note) in SETTINGS {
        println!("  \"{name}\": \"{value}\"    {note}");
    }
}

/// VS Code 用户设置文件的位置。找不到 VS Code 的设置文件夹就返回 None。
fn settings_path() -> Option<PathBuf> {
    let config_dir = if cfg!(windows) {
        PathBuf::from(env::var_os("APPDATA")?)
    } else if cfg!(target_os = "macos") {
        env::home_dir()?.join("Library").join("Application Support")
    } else {
        match env::var_os("XDG_CONFIG_HOME") {
            Some(dir) => PathBuf::from(dir),
            None => env::home_dir()?.join(".config"),
        }
    };
    let user_dir = config_dir.join("Code").join("User");
    user_dir.is_dir().then(|| user_dir.join("settings.json"))
}

/// 是不是我们加的行：既有记号，又是 rust-analyzer 的设置。
fn is_our_line(line: &str) -> bool {
    line.contains(MARK) && line.contains("\"rust-analyzer.")
}

/// 去掉我们加的行，其他内容原样保留。
fn without_our_lines(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|line| !is_our_line(line))
        .collect()
}

/// 在开头的 `{` 那一行后面加上我们的设置。
/// 返回 (新的全文, 加了哪几行, 因为已经有同名设置而跳过的名字)。
/// 文件的写法认不出来（开头不是单独一行的 `{`）就返回 None。
fn with_our_lines(text: &str) -> Option<(String, Vec<String>, Vec<&'static str>)> {
    // 跳过开头的空行和 // 注释，下一行必须是单独的 {
    let mut insert_at = 0;
    for line in text.split_inclusive('\n') {
        insert_at += line.len();
        let content = line.trim();
        if content.is_empty() || content.starts_with("//") {
            continue;
        }
        if content == "{" && line.ends_with('\n') {
            break;
        }
        return None;
    }
    let rest = text.get(insert_at..).filter(|rest| !rest.is_empty())?;

    // { 后面第一行有内容的：照它的缩进；它要是 }，说明设置是空的
    let next = rest
        .lines()
        .find(|line| !line.trim().is_empty() && !line.trim().starts_with("//"))?;
    let object_is_empty = next.trim_start().starts_with('}');
    let indent = if object_is_empty {
        "    "
    } else {
        &next[..next.len() - next.trim_start().len()]
    };
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };

    let (wanted, skipped): (Vec<_>, Vec<_>) = SETTINGS
        .iter()
        .partition(|(name, _, _)| !text.contains(&format!("\"{name}\"")));
    let added: Vec<String> = wanted
        .iter()
        .enumerate()
        .map(|(i, (name, value, note))| {
            // 后面还有别的设置，才需要逗号
            let last = i + 1 == wanted.len() && object_is_empty;
            let comma = if last { "" } else { "," };
            format!("{indent}\"{name}\": \"{value}\"{comma} {MARK}{note}{newline}")
        })
        .collect();

    let new = format!("{}{}{}", &text[..insert_at], added.concat(), rest);
    let skipped = skipped.iter().map(|(name, _, _)| *name).collect();
    Some((new, added, skipped))
}

/// 先写到旁边的临时文件，再改名换上去；中途出事也不会留下半个设置文件。
fn write_safely(path: &Path, text: &str) -> io::Result<()> {
    let temp = path.with_extension("json.cargo-zh-tmp");
    fs::write(&temp, text)?;
    fs::rename(&temp, path).inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })
}
