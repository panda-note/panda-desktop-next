# Panda Note 开发与调试

本文面向接手本仓库的开发者和代码 agent。项目根目录是仓库根目录，应用入口是 `App.tsx`。

## Windows 环境

- 使用 `rust-toolchain.toml` 指定的 Rust 工具链和 MSVC C++ Build Tools。
- `ext/nsvim-native/Cargo.toml` 锁定 NSH Rust crates 为 `0.7.2`。本机安装的 NSH CLI 也用 `0.7.2`，不要用系统 PATH 里其他版本代替。
- 当前机器的 CLI 路径：`%LOCALAPPDATA%\nsh-0.7.2\nsh\bin\nsh.exe`。
- 建议复用本机的构建缓存，避免在仓库内新建一套大型 `target`：

```powershell
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\PandaNextBuild\0.2.7\native-target"
$nsh = "$env:LOCALAPPDATA\nsh-0.7.2\nsh\bin\nsh.exe"
```

## 启动和构建

在仓库根目录运行：

```powershell
# 开发窗口；TSX 修改会重新加载，Rust 修改会触发重建/重启
& $nsh run

# 检查 Rust、生成 NSH 类型并检查 TSX
& $nsh check

# 构建 Rust crate 和 App.tsx bundle
& $nsh build

# 单独检查 Rust 主程序和库
cargo check --locked -p nsvim-native --lib --bins
```

需要可直接启动的 Windows 调试二进制和旁置的 NSH bundle 时：

```powershell
# 可先设置 CARGO_TARGET_DIR；脚本默认使用 D:\panda-next-debug
./scripts/dev-build.ps1

# 输出位置：$env:CARGO_TARGET_DIR\debug\panda.exe
# bundle：$env:CARGO_TARGET_DIR\debug\nsh\
```

脚本会优先选用 `%LOCALAPPDATA%\nsh-0.7.2\nsh\bin\nsh.exe`。不要误启动旧的 `nsvim.exe`；桌面程序名是 `panda.exe`。

## 代码入口

| 位置 | 内容 |
| --- | --- |
| `App.tsx` | 应用根组件、主窗口布局、Workspace 和全屏弹层挂载 |
| `src/panda.tsx` | 笔记/待办主界面、侧栏、列表、全局搜索、状态栏 |
| `src/note-preview.tsx` | Markdown 预览、图片和预览右键菜单 |
| `src/todo-detail.tsx` | Todo 详情和编辑区域 |
| `src/overlays/` | SPC leader、搜索 picker、原生风格右键菜单的 TSX 显示层 |
| `src/settings/` | 设置页和实例管理界面 |
| `ext/nsvim-native/src/app/` | Rust 应用状态、按键路由、命令、实例、缓存与同步逻辑 |
| `ext/nsvim-native/src/exports/` | 暴露给 TSX 的 NSH 组件、状态和调用接口 |
| `ext/nsvim-native/src/ui/` | 原生编辑器、图标和原生绘制的菜单/弹层 |
| `crates/editor-core/` | Vim 编辑器核心和文本缓冲区 |
| `theme.json` | 颜色和主题 token；界面样式优先使用 token，不要写硬编码颜色 |

界面状态由 Rust 持有，TSX 通过 `nsvim-native` 导出的 API 读取和请求修改。改键盘行为先查 `ext/nsvim-native/src/app/keys.rs` 与 `palette.rs`；改 SPC 弹层时同时确认 `App.tsx` 挂载了 `Overlays`，以及 `src/overlays/Leader.tsx` 的展示没有被移除。

## 本地数据与实例

- 配置目录由 `dirs::config_dir()/nsvim-next` 决定；Windows 通常位于 `%APPDATA%\nsvim-next`。实例列表保存在该目录的 `server.json`，应用设置在 `config.toml`。
- 同步缓存与本地草稿由 `config::state_dir()` 管理；Windows 通常位于 `%LOCALAPPDATA%\nsvim-next` 下的 `panda` 子目录。
- 可通过绝对路径环境变量 `NSVIM_NEXT_HOME` 指定独立的配置和状态根目录。该变量适合隔离调试数据，例如：

```powershell
$env:NSVIM_NEXT_HOME = "$env:TEMP\panda-next-agent-debug"
# 设置后再启动 nsh run；配置和状态写入该临时目录
& $nsh run
```

- `NSVIM_NEXT_HOME` 不保证隔离系统凭据管理器中的凭据。调试连接请使用专门的测试实例/凭据，不要对生产实例做删除、清空 Trash、批量移动或修改操作。
- 启动时会先使用本地缓存展示已有工作区，再进行同步。遇到空白界面或同步异常时，先看 `ext/nsvim-native/src/app/panda_cache.rs`、`panda_drafts.rs` 和实例连接逻辑，不要先清缓存。

## 调试顺序

1. 复现前记录当前窗口页面、选中对象、连接状态和是否来自缓存。
2. 先沿 TSX 组件找到显示入口，再沿其调用的 `Panda`/`Shell` API 查 Rust 状态与事件。
3. 修改 TSX 后运行 `nsh check` 或 `nsh build`；修改 Rust 后运行 `cargo check --locked -p nsvim-native --lib --bins`，需要实际窗口时再运行 `nsh run`。
4. UI 构建警告里的 unknown class 和导出缺少文档都要核实；Tailwind 类必须是 NSH 支持的类。
5. 如果窗口已运行，使用 `nsh run` 的重建/重启流程，避免同时启动旧的 `panda.exe` 实例来判断结果。

仓库当前仍包含早期 NsVim 文档。涉及 Panda Note 的桌面 UI、实例、Todo 和同步行为时，以本文件、`README.md` 和对应源码为准；不要把旧文档中的 `nsvim` 二进制名、旧布局说明当作 Panda 行为。

## 接手前

当前工作分支为 `panda`。开始前先运行 `git status --short --branch`，确认其他人留下的改动；不要用 `git reset --hard`、`git clean` 或切换分支来清理工作区。仓库可能有尚未提交的用户修改，改动时保留它们，并只提交自己负责的文件。
