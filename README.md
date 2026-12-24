# Markdown 编辑器（Rust + CPUI）

一个纯 CPU 渲染的 Markdown 预览 / 编辑器桌面应用：左边写 Markdown，右边实时看到渲染效果。界面完全由 [CPUI](https://cpui.io)（即时模式 UI，CPU 软件光栅，不需要显卡）绘制，Markdown 解析用 `pulldown-cmark`。

## 功能

- **打开 / 另存**：`打开` 按钮或 `Ctrl+O`；保存 `Ctrl+S`，另存为 `Ctrl+Shift+S`
- **文件夹列表**：左栏列出当前目录下的 Markdown 文件，点一行即切换文档；`选择` 可换目录
- **实时预览**：标题、段落、粗斜体、行内代码、链接、删除线、引用、有序 / 无序 / 任务列表、围栏代码块（带语言标签）、表格、分割线
- **可拖分栏**：编辑区和预览区之间那条竖线可以拖动，键盘聚焦后方向键也能调
- **状态栏**：行 / 列、总行数、字数，以及最近一次操作的结果和文件路径
- **未保存保护**：有改动时标题和文件名旁显示圆点，切换文档会提示先保存，不会静默丢内容
- **深 / 浅色主题**跟随系统

## 快捷键

| 按键 | 作用 |
| --- | --- |
| `Ctrl+O` | 打开文件 |
| `Ctrl+S` | 保存（新文档会弹出另存为） |
| `Ctrl+Shift+S` | 另存为 |
| `Ctrl+B` | 显示 / 隐藏文件列表 |
| `Ctrl+E` | 显示 / 隐藏预览 |

## 运行

```powershell
cargo run                 # 打开内置示例文档
cargo run -- D:\notes\a.md   # 直接打开指定文件
cargo test                # 解析器与文件读写的单元测试
cargo build --release     # 产物在 target\release\markdown-editor.exe
```

命令行传入的文件路径会作为启动时打开的文档。

## 代码结构

| 文件 | 职责 |
| --- | --- |
| `src/main.rs` | 入口：窗口参数、主题、启动 `cpui::run` |
| `src/app.rs` | 应用状态与界面：顶栏、文件列表、编辑区、预览分栏、状态栏、文件对话框、快捷键 |
| `src/markdown.rs` | `pulldown-cmark` 事件流 → 与 UI 无关的块树 `Block` / `Span` |
| `src/preview.rs` | 块树 → CPUI 控件（标题字号、代码块底色、任务列表勾选框、表格等） |
| `src/document.rs` | 文件读写（含 UTF-8 BOM）、目录扫描、行列换算、字数统计 |

解析和渲染是分开的：`markdown::parse` 只产出纯数据结构，方便单测；`preview::render` 只负责把它画出来。文本发生变化时按内容比较（`parsed_for`）决定是否重解析，避免每帧重复解析。

## 依赖

- `cpui 0.4.3`（含 `cpui-render`）— CPU 渲染的 GUI 框架
- `pulldown-cmark 0.13.6` — CommonMark 解析

工具链固定在 `rust-toolchain.toml` 的 1.100.1（`cpui` 需要 edition 2024，MSRV 1.89）。
