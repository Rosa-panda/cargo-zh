# cargo-zh

给 cargo 的英文报错配上中文解释。

用法和平时一样，只是把 `cargo` 换成 `cargo zh`：

```
cargo zh build
cargo zh run
cargo zh test
```

英文原文一个字都不改，中文写在对应英文的下面，用 `└─` 标出来。平时照样用 `cargo build`，想看中文的时候再用 `cargo zh build`，两者互不影响。

## 效果

```
error[E0382]: borrow of moved value: `s`
              └─ `s` 已经被搬走了，还想借来用；用 & 借，或者 .clone() 复制一份
 --> src\main.rs:4:16
  |
2 |     let s = String::from("你好");
  |         - move occurs because `s` has type `String`, which does not implement the `Copy` trait
  |           └─ 被搬走的原因：`s` 的类型是 `String`，这个类型不会自动复制
3 |     let t = s;
  |             - value moved here
  |               └─ 在这里被搬走了
4 |     println!("{s}");
  |                ^ value borrowed here after move
  |                  └─ 搬走之后，又在这里借用
  |
help: consider cloning the value if the performance cost is acceptable
  |   └─ 建议：用 .clone() 复制一份
  |
3 |     let t = s.clone();
  |              ++++++++

warning: unused variable: `t`
         └─ 变量 `t` 定义了但没用过
```

能翻译的内容：

- **报错标题**：`error[E0382]: ...` 这一行。报错里的变量名、类型名会直接填进中文，比如"要的是 `i32`，给的是 `i64`"。
- **代码下面的标注**：`^^^` 和 `---` 旁边的那句话。
- **help 和 note**：编译器给的建议和补充说明。
- **cargo 自己的提示**：比如"编译失败"、"测试全部通过"、找不到 `Cargo.toml` 等等。
- **测试结果**：`cargo zh test` 的 `test result: ok` / `FAILED`、断言失败的信息。

不会翻译的内容：报错里引用的源代码行（`3 |     let t = s;` 这种），那是你写的代码，原样保留。

## 安装

需要 Rust 1.88 或更新的版本（用 `rustc --version` 查看）。

一行命令直接装：

```
cargo install --git https://github.com/Rosa-panda/cargo-zh
```

或者先下载代码再装（想自己改词典的话用这种）：

```
git clone https://github.com/Rosa-panda/cargo-zh
cd cargo-zh
cargo install --path .
```

装好以后，程序会放在 `~/.cargo/bin` 里（Windows 是 `%USERPROFILE%\.cargo\bin`）。装 Rust 的时候这个目录已经加进 PATH 了，所以在任何项目里都能直接用 `cargo zh`。

检查有没有装好：直接运行 `cargo zh`，会打印出用法说明。

卸载：

```
cargo uninstall cargo-zh
```

## 用法

```
cargo zh build     编译
cargo zh run       编译并运行
cargo zh test      运行测试
cargo zh check     只检查，不生成程序
cargo zh clippy    更严格的代码检查
```

`zh` 后面可以接 cargo 的任何参数，都会原样交给 cargo，例如：

```
cargo zh run -- 参数1 参数2
cargo zh test --release
cargo zh build -p 某个包
```

其他事情都和原版 cargo 一样：

- 退出码和 cargo 相同（编译失败是 101），脚本里可以照常判断成功还是失败。
- 输出的顺序和 cargo 相同。
- `cargo zh run` 运行的程序可以正常读键盘输入。
- 颜色规则和 cargo 相同：在终端里有颜色；输出到文件或管道时没有颜色；设置了 `CARGO_TERM_COLOR=always`/`never` 或 `NO_COLOR` 时，按设置来。

## 工作原理

cargo-zh 自己不编译任何东西，它只是在中间转一手：

1. 启动真正的 cargo，参数原样交过去。
2. 对编译类的命令（build、check、run、test、bench、clippy、doc、rustc、rustdoc），自动加上 `--message-format=json-diagnostic-rendered-ansi`。这样编译器会把每条报错的结构交出来：标题是哪句、错误编号是多少、每个标注写了什么、每条 help/note 写了什么。
3. 显示的仍然是编译器排好版的原文；cargo-zh 只是按这些结构找到对应的行，在下面插入中文。所以不会把你的代码误当成报错去翻译。
4. 其他命令（比如 `cargo zh new`、`cargo zh add`），或者你自己写了 `--message-format`，就只逐行翻译 cargo 的提示，标准输出原样不动。

查中文的顺序：

1. 先按句子查 `dict.txt`，这本词典的解释最具体；
2. 查不到的话，再按错误编号（E0382）或 lint 名字（`unused_variables`）查 `codes.txt`。这本覆盖面更广，可以保证每条报错的标题至少有一句大意。

## 词典

两本词典都在项目根目录，编译的时候会打包进程序。

| 文件 | 内容 | 例子 |
|---|---|---|
| `dict.txt` | 按句子翻译 | `` unused variable: `{1}`=变量 `{1}` 定义了但没用过 `` |
| `codes.txt` | 按错误编号或 lint 名字翻译 | `E0382=值已经被搬走了，又用了一次；…` |

格式：

- 每行一条，写成 `英文=中文`。
- 只在第一个 `=` 处切开，所以**英文里不能有 `=`**，中文里可以有。
- `#` 开头的行是注释，空行会跳过。
- 从上往下找，用第一条对上的，所以**越具体的条目越要往前放**。比如 `immutable borrow occurs here` 必须放在 `mutable borrow occurs here` 前面，不然前者会被后者截胡。
- `dict.txt` 的英文里可以写占位符 `{1}` `{2}` …，代表会变的部分（变量名、类型名）。中文里写同样的占位符，就会被换成匹配到的那段文字。
  - 占位符要按 `{1}` `{2}` … 的顺序写；
  - 英文不能以占位符开头；
  - 编译器写的 `{integer}`、`{float}` 会自动换成"整数"、"小数"。

`codes.txt` 里每个错误编号的意思都和 `rustc --explain 编号` 核对过；lint 名字和 `rustc -W help`、`cargo clippy --explain` 核对过。

### 加词条

遇到没翻译的句子，把它加进 `dict.txt`（通常放在同类条目附近），然后重新安装：

```
cargo install --path .
```

改完词典**一定要重新安装**，因为词典是打包进程序里的。

### 不重新安装，临时换一本词典

把环境变量设成你自己的词典文件路径，cargo-zh 就会改用那个文件：

| 环境变量 | 替换哪本 |
|---|---|
| `CARGO_ZH_DICT` | `dict.txt` |
| `CARGO_ZH_CODES` | `codes.txt` |

```
# bash
CARGO_ZH_DICT=~/my-dict.txt cargo zh build

# PowerShell
$env:CARGO_ZH_DICT = "C:\my-dict.txt"; cargo zh build
```

文件读不到的时候，会提示一句，然后继续用内置的词典。

## 已知的限制

- **Windows 上 `cargo zh test` 的测试结果没有颜色。**
  - 中文翻译照常显示，只是 `ok` / `FAILED` 不再变绿变红。
  - 原因：Windows 上的测试程序是用控制台 API 上色的，输出被 cargo-zh 接过来以后就上不了色。
  - 其他系统没有这个问题。
- **编译结束以后，程序自己的 stdout 和 stderr 会合在一起，都从 stdout 输出。**
  - 在终端里看不出区别。
  - 只有在单独重定向 stderr（比如 `2> err.txt`）的时候，结果才会和原版不同。
- **编译器临时拼出来的说明没有翻译。**
  - 有少数说明不在报错的结构里，是编译器排版时临时加上的，比如 `this error originates in the macro ...`。
  - 这些句子没有中文。
- **纯类型名不翻译。**
  - 有些标注只写了一个类型名，比如 `` `i32` ``。
  - 这种本来就不需要翻译，会原样保留。
- **翻译是按句子查表，不是逐字翻译。**
  - 编译器以后新增或改写的句子，要往词典里补了才会有对应的中文。
  - 补上之前，标题仍然能按错误编号显示大意。

## 项目结构

```
src/
  main.rs   找出子命令、决定走 JSON 模式还是文字模式、启动 cargo、传回退出码
  json.rs   读 cargo 的 JSON 输出，按报错结构找到对应的行，插入中文
  text.rs   逐行转发普通文字（cargo 的提示、程序输出），顺便翻译
  dict.rs   读词典，匹配句子和占位符
  term.rs   终端相关：去掉颜色码、认出源代码行、对齐中文、Windows 开启颜色
dict.txt    按句子翻译的词典
codes.txt   按错误编号翻译的词典
```

## 许可证

[MIT](LICENSE)：随便用、随便改、随便转发，保留许可证声明就行。

