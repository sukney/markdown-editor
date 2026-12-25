# Markdown 编辑器（Rust + CPUI）

[**English**](README.en.md) | 中文

一个纯 CPU 渲染的 Markdown 预览 / 编辑器桌面应用：左边写 Markdown，右边实时看到渲染效果。界面完全由 [CPUI](https://cpui.io)（即时模式 UI，CPU 软件光栅，不需要显卡）绘制，Markdown 解析用 `pulldown-cmark`。界面支持**中文 / English 切换**，选择会记住。

> **English overview.** A Markdown preview/editor desktop app in Rust, drawn entirely by [CPUI](https://cpui.io) with CPU software rasterization — no GPU needed. Edit on the left, see the rendered page on the right, and the right pane follows the left as you scroll so both sides always show the same place. It opens `.md` files (button, `Ctrl+O`, or drag-and-drop), shows images, renders `$…$` / `$$…$$` math and `\ce{}` chemistry, previews the real A4 paper with page-by-page render progress, exports a searchable PDF, and prints to the default printer. The whole UI ships in Chinese and English — switch with the `EN` / `中文` button in the header; the choice is saved to `%LOCALAPPDATA%\markdown-editor\settings.txt` and restored on the next launch. `.\package.ps1` produces a single GUI exe in `dist\` — double-clicking it opens the window with no console window behind it, at 5.74 MB (3.90 MB with `-Profile tiny`); see [打包](#打包). See [界面语言](#界面语言中文--english) for details.

## 界面

左边写 Markdown，右边同一位置就是渲染结果；滚动源码区，预览按源码行号跟着走。

![编辑器双栏：左栏源码，右栏实时预览，公式、化学式、积分与根号均由 CPU 自绘排版](assets/screenshots/formulas.png)

`Ctrl+P` 直接看到真纸面——预览里就是导出 PDF 的那一版，分页、页边距、公式字形和打印结果完全一致。

![打印预览：A4 210×297 mm，共 2 页，逐页渲染并显示进度](assets/screenshots/print-preview.png)

## 获取

| 平台 | 下载 | 源码 |
| --- | --- | --- |
| GitHub | [Releases · v1.0.0](https://github.com/sukney/markdown-editor/releases/tag/v1.0.0) | `git clone https://github.com/sukney/markdown-editor.git` |
| Gitee（国内更快） | [发行版 · v1.0.0](https://gitee.com/leus/markdown-editor/releases/tag/v1.0.0) | `git clone https://gitee.com/leus/markdown-editor.git` |

两个平台的发行版都挂同样的两个文件：

- `markdown-editor.exe` — 5.74 MB，release 构建，双击即用，不需要安装 Rust 或 .NET
- `markdown-editor-tiny.zip` — 2.06 MB，体积优先构建（exe 3.90 MB，CPU 渲染稍慢）

**自己构建**：需要 Rust 1.89+（仓库内 `rust-toolchain.toml` 固定 1.100.1）；`cargo build --release` 出 `target\release\markdown-editor.exe`，或 `.\package.ps1` 出包校验（见 [打包](#打包)）

许可证 MIT

## 功能

- **打开 / 另存**：`打开` 按钮或 `Ctrl+O`；保存 `Ctrl+S`，另存为 `Ctrl+Shift+S`
- **拖拽打开**：把 `.md` 文件从资源管理器拖到窗口任意位置松手即可打开；拖进来的如果是文件夹，则直接用它作左侧文件列表的根目录。**只接受 Markdown 扩展名**（`.md` / `.markdown` / `.mdown` / `.mkd` / `.mdx` / `.txt`），拖进 PDF、图片、压缩包一律拒绝并在状态栏说明，不会把二进制内容塞进编辑器
- **文件夹列表**：左栏列出当前目录下的 Markdown 文件，点一行即切换文档；`选择` 可换目录
- **实时预览**：标题、段落、粗斜体、行内代码、链接、删除线、引用、有序 / 无序 / 任务列表、围栏代码块（带语言标签）、表格、分割线、**图片**、**公式与特殊符号**（都见下文）
- **两栏同步滚动**：滚源码区预览跟着走，按源码行号对齐（不是按百分比），两边看到的是同一处内容；滚预览不反向拉源码区（详见下文）
- **可拖分栏**：编辑区和预览区之间那条竖线可以拖动，键盘聚焦后方向键也能调
- **打印预览**：`Ctrl+P` 或顶栏 `打印` 打开整窗 A4 预览，看到的就是真纸面（逐页渲染导出 PDF），确认后点 `打印`；`Esc` 回编辑（详见下文）
- **导出 PDF**：`PDF` 按钮或 `Ctrl+Shift+P`，按 A4 排版写成 `.pdf` 文件；导出中按钮与状态栏都显示已用秒数，完成给出文件大小和耗时，失败红字给原因（详见下文）
- **图标**：顶栏、侧栏按钮都有图标；窗口标题栏 / 任务栏图标与 exe 文件图标同为 `assets/icon.ico`
- **状态栏**：行 / 列、总行数、字数，以及最近一次操作的结果和文件路径
- **未保存保护**：有改动时标题和文件名旁显示圆点，切换文档会提示先保存，不会静默丢内容
- **深 / 浅色主题**跟随系统
- **中英双语界面**：顶栏 `EN` / `中文` 一点即切，无需重启，选择会记住（详见下文）

## 界面语言（中文 / English）

界面是完整双语，不是只翻译顶栏几个按钮：顶栏、文件列表、状态栏、打印预览、导出结果页、每一条错误原因都有中英两套文案。

- **切换**：顶栏 PDF 按钮右边那个按钮，中文界面下写 `EN`，英文界面下写 `中文`，点一下当场生效；窗口标题也跟着变（`未命名.md — Markdown 编辑器` ↔ `Untitled.md — Markdown Editor`）。界面语言不影响快捷键，`Ctrl+P`、`Ctrl+Shift+P` 两边一样
- **记住选择**：写入 `%LOCALAPPDATA%\markdown-editor\settings.txt`，一行 `lang=zh` 或 `lang=en`；下次启动直接沿用。实测：切到英文后重启，标题仍是 `Untitled.md — Markdown Editor`，顶栏仍是 `Open / Save / Save as / Print / PDF / 中文 / Files / Preview`
- **首次启动**：没有这份设置文件时按系统界面语言定，Windows 上取 `GetUserDefaultUILanguage()`，主语言 ID `0x04`（简繁中文）判中文，其余一律英文
- **欢迎示例文档有两份**：切换语言时，只有「没打开任何文件、正文还是那份未改动的欢迎示例」才会整篇换成对应语言；已经打开的文档、正在编辑的内容一个字都不动
- **切换即重绘**：按钮动作是在这一帧画完之后才处理的，所以切语言时要主动 `ui.request_repaint()` 一次。少了这一步，界面会停在「上半截还是中文、下半截已经英文」的那一帧上（实测过：标题栏和状态栏变了，顶栏按钮还是旧语言）
- **文案写在调用点，不用 key 表**：`i18n::t(lang, "打开", "Open")`，带变量的用 `i18n::tf(lang, || format!("已导出 {name}"), || format!("Exported {name}"))`。改一个按钮不必在两张表之间找，也不会出现「中文加了、英文忘了」的 key 对不上
- **导出与打印的失败原因同样双语**，例如 `写不进 推广.pdf：拒绝访问。(os error 5)` ↔ `Could not write 推广.pdf: Access is denied. (os error 5)`，`浏览器没有生成 PDF（试了 4 次）` ↔ `The browser did not produce a PDF (4 attempts)`

中英对照（顶栏与常见状态）：

| 中文 | English |
| --- | --- |
| 打开 / 保存 / 另存为 | Open / Save / Save as |
| 打印 / PDF / 关闭预览 | Print / PDF / Close preview |
| 侧栏 / 预览 | Files / Preview |
| 选择（换目录） | Pick |
| 最小化 / 还原 / 关闭 | Minimize / Restore / Close |
| 已导出 xxx.pdf | Exported xxx.pdf |
| 导出失败 | Export failed |
| 打开所在文件夹 / 好 | Show in folder / OK |
| 正在渲染第 2/20 页 · 已用 4 秒 | Rendering page 2/20 · 4s elapsed |
| 第 244 行，第 32 列 · 244 行 · 2439 字 | Line 244, Col 32 · 244 lines · 2439 words |

实测（本机 2560×1560、125% 缩放）：中文界面点 `EN` 后按钮立刻变 `Open | Save | Save as | Print | PDF | 中文 | Files | Preview`，状态栏变 `Line 64, Col 30 · 65 lines · 390 words · Unsaved new document`；英文界面导出 `推广.md` 用时 4 秒，结果页 `Exported 推广.pdf` / `The PDF is on disk now — open it or send it.` / `1.7 MB · 4s`；英文界面 `Ctrl+P` 预览抓到 `Rendering page 4/16`、`4s elapsed`、进度条、`page 4 / 16`。

## 窗口与布局

- 无系统标题栏：`decorations: false`，顶栏由应用自绘，拖动顶栏空白处即可移动窗口；右上区三个按钮是最小化 / 最大化或还原 / 关闭（`Ctrl` 之外不占用快捷键）
- 布局尺寸取 `max(ui.window_size(), 客户区物理像素 ÷ scale)` 两路中的大者：`window_size()` 是这一帧真正能画到的画布，客户区尺寸能让布局在 cpui 还没换画布时提前跟上；客户区更大就顺手催一帧重绘。125% / 150% 缩放下都能正好铺满窗口，右边和底部不会留黑边
- 主窗口不是「本进程第一个可见窗口」——拖拽时的 OLE 提示窗、输入法辅助窗也是本进程的顶层窗口。这里枚举本进程所有**无属主**的可见窗口，取客户区面积最大的那个并缓存（失效时重新枚举），否则会按一个辅助小窗的尺寸排版，界面缩在左上角
- 窗口变窄时自动让位：先收起左侧文件列表（< 900 逻辑像素），再收起预览只留编辑区（< 620 逻辑像素），内容始终不溢出窗口
- 编辑区 / 预览区的分栏线宽度会被限制在 `[240, 容器宽 - 220]` 之间，拖动或缩放窗口都不会把预览挤到窗口外

## 图片

`![说明](路径)` 直接显示：

- **相对路径按文档所在目录解析**，例如文档在 `D:\notes\note.md`，写 `![](pics/a.png)` 就读 `D:\notes\pics\a.png`；也支持绝对路径和 `file:///D:/...`
- 路径里的中文和空格不用转义，`images/01-入场流程画布.png` 直接写；浏览器需要的 URL 编码由导出流程自己处理，预览和 PDF 用同一套解码
- 支持 `png` / `jpg` / `jpeg` / `webp`（由 `cpui` 的 `png`、`jpeg`、`webp` 特性解码，纯 CPU 解码，不需要显卡）
- 尺寸按预览区可用宽度等比缩小，**只缩不放**，另有 540 像素的高度上限，避免超长图把整页挤掉；点击预览面板滚动即可看全
- 一张图独占一段时按块级图片显示；夹在文字中间的图片（`文字 ![x](a.png) 文字`）只显示替代文字，不影响排版
- 取不到图（文件不存在、网络地址、`data:`）时显示占位块：图标 + 替代文字 + 原始地址，不会静默消失
- 解码结果按绝对路径缓存在内存里（上限 48 张），切换文档时清空，所以换目录后同名图片不会串
- 导出 PDF 时，相对图片路径会被改写成 `file://` 绝对地址，图片同样会嵌进 PDF
- 导出、打印预览、直接打印用的是**和右栏预览完全相同的基准目录**（当前文档所在目录）：左侧文件列表切到别的文件夹，不会让导出的 PDF 变成一堆破图占位

## 打印预览

点顶栏 `打印`（打印机图标）或按 `Ctrl+P`：界面整窗切成 A4 纸面预览，`Esc` 或顶栏 `关闭预览` 回到编辑。

- 预览里**不是另画一份版式**，而是先把文档导出成 PDF，再把这个 PDF 逐页渲染成图片铺在纸面上。所以预览里的分页位置、页边距、表格断行、公式字形，和真打出来、和 `导出 PDF` 生成的文件完全一致
- 渲染走系统自带的 WinRT `Windows.Data.Pdf`（`PdfDocument` → `PdfPage.RenderWithOptionsToStreamAsync`），不需要第三方 PDF 库；页面按 1100 像素宽渲染，公式是矢量缩放后的清晰度
- 顶栏左侧显示页数与纸张（`共 2 页 · A4 210×297 mm`），右侧是 `打印` / `关闭预览` 和三个窗口按钮；页与页之间可滚动，每页底部标 `第 i 页 / N`
- 生成在后台线程跑：先导 PDF 到临时目录、渲染完位图再回传（`cpui::Bitmap` 由 `Arc` 共享，可以直接跨线程传），期间界面不卡
- 生成过程**有进度、有计时**，不会让人对着空窗口猜是不是卡死。顶栏只写 `预览生成中…`，具体步骤放在正文中央：
  - 排版阶段：`正在排版成 PDF…`，下一行 `已用 4 秒（图片多的文档排版要一会儿）`
  - 渲染阶段：`正在渲染第 2/20 页`、`已用 4 秒`，下面一条 320 px 宽、6 px 高的圆角进度条（已完成页数 / 总页数），再下一行 `2 / 20 页`
  - 进度来自 `pdfview::render_pages_with(pdf, |done, total| …, lang)`：进循环前报一次 `0/总页数`，每渲染完一页报一次，后台线程把每个事件 `send` 回界面，一帧里攒下的事件全部取完再画
- 页数上限 20 页：一页 1100×1556 的 RGBA 约 6.7 MB，20 页约 134 MB。超出的部分不渲染，状态里提示「只渲染了前 N 页」
- 打印走的是和之前一样的 `--kiosk-printing` 通道，只是入口挪到了预览里，点之前能先看清成品；打印中按钮变 `打印中` 并禁用，结束后顶栏显示「已发送到打印机「…」」
- 预览期间编辑类快捷键暂时不响应（`Ctrl+P` 重复按也只会保留当前预览），避免在只看纸面的状态里误改文档或重复导出
- **导出失败时看得见原因**：弹窗会列出每次尝试的 headless 模式、配置、退出码、耗时和浏览器的第一句报错，并给出 `%LOCALAPPDATA%\markdown-editor\export.log`；每次尝试的产物大小与 stderr 摘要都记在这个文件里，出问题直接看它，不用猜
- 浏览器退出不等于 PDF 写完：Chromium 的打印是异步写盘，大文档上主进程常先以退出码 0 结束、文件一两秒后才落盘。所以判定成败前会等文件体积稳定（最多 8 秒），再改名成正式 `.pdf`；改名遇到浏览器还握着句柄时会重试，不会把上一次的成品毁掉

实测：`Ctrl+P` 打开 `examples/formulas.md` 的预览，`共 2 页 · A4 210×297 mm`，首页公式清晰、第二页可滚动看到；点 `打印` 后打印队列出现 `formulas`、2 页、约 379 KB 的作业，与预览页数一致；`Esc` 即刻回到三栏编辑界面。带 19 张图片的 `推广.md`（16 页）预览实测：第 4 秒抓到 `正在渲染第 3/16 页 · 已用 4 秒` 与进度条，第 6.8 秒出全部 16 页。

## 导出 PDF

点顶栏 `PDF`（图标 + 文案）或按 `Ctrl+Shift+P`：

- 文档已保存过 → 直接在同目录生成同名 `.pdf`，例如 `a.md` → `a.pdf`
- 还是新文档（没有路径）→ 弹出另存为对话框选择位置，没写后缀会自动补 `.pdf`

实现方式：`pulldown-cmark` 先把 Markdown 转成 HTML，套上一份 A4 打印样式（`@page` 页边距、中文字体栈、代码块 / 表格 / 引用 / 任务列表样式、`break-inside: avoid` 防止条目被切开），再交给系统自带的 **Edge 或 Chrome** 用 `--headless=new --print-to-pdf` 打印。因此：

- 不需要额外安装 PDF 库，生成的 PDF 里文字可选中、可搜索
- 需要机器上有 Edge 或 Chrome（本机默认找 `C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe`，也可以用环境变量 `MARKDOWN_EDITOR_BROWSER` 指定浏览器可执行文件）
- 文档里的相对图片路径会改写成绝对 `file://` 地址，所以本地图片能打进 PDF
- 导出在后台线程里跑，界面不卡；期间 `PDF` 按钮变成“导出中 12s”（带已用秒数）并禁用，状态栏同时滚动显示“正在导出 PDF… 已用 12 秒”
- **结束时弹出一个整窗结果页**（不是小浮层：CPUI 里叠层定位不可靠，浮层会固定偏在一边，所以整窗切换更稳）：
  - 成功：`✓ 已导出 推广.pdf` + 完整路径 + `1.7 MB · 用时 4 秒`，两个按钮 `打开所在文件夹`（资源管理器里选中该文件）与 `好`
  - 失败：`⚠ 导出失败`，下面逐行写原因。点 `好` / `Esc` / 顶栏关闭都能退出，退出后状态栏仍保留这次结果
- 失败原因会尽量指到具体环节，不再只有一句“失败了”：
  - `写不进 推广.pdf：拒绝访问。(os error 5)。若这份 PDF 正在阅读器里打开，先关掉再导出`
  - `浏览器没有生成 PDF（试了 4 次）：` 后面每次尝试一行，形如 `--headless=new（复用配置）：退出码 0，原因…`
  - `导出超时（超过 180 秒没跑完，已结束浏览器）：…`
- 一次导出会按顺序试 4 种组合才判失败：`{复用配置, 全新配置} × {--headless=new, --headless}`。复用配置是 `%LOCALAPPDATA%\markdown-editor\browser-profile`，全新配置是本次临时目录里的 `profile-clean`。因此出现下列情况也能自愈：这个固定 profile 被上一次没退干净的浏览器锁住、被写坏、或新版 headless 在该机器上不工作
- 导出先写临时文件 `<名字>.exporting.pdf`，成功才 `rename` 覆盖目标；中途失败删掉临时文件，不动上一次导出的 PDF。故意保留 `.pdf` 结尾，避免浏览器因为扩展名不放行而不写文件
- 带 19 张本地截图的 `推广.md` 实测 4–8 秒出 1.7 MB；失败路径（用独占锁占住 `推广.pdf` 模拟“阅读器里开着”）实测 4 秒弹出结果页并写明 `拒绝访问 (os error 5)`，旧 PDF 1,742,856 字节原样保留、无残留临时文件

## 拖拽打开

- 从资源管理器（或任何支持拖放的程序）把文件拖到窗口上，界面会出现“松开鼠标即可打开”的提示层，松手即打开该文档，并把左侧文件列表切到它所在目录
- 拖入文件夹：只切换文件列表的根目录，不打开文档
- 一次拖入多个文件：只打开第一个 `.md` / `.markdown` / `.txt`，状态栏会提示忽略了几个
- 支持 `.md` / `.markdown` / `.mdown` / `.mkd` / `.mdx` / `.txt`
- 有未保存改动时拖入新文件不会覆盖当前内容，状态栏提示先保存（和 `Ctrl+O` 一致）
- 实现用 CPUI 的 `ui.dropped_files()` 与 `ui.files_hovering()`，Windows 下走 OLE `IDropTarget`（`RegisterDragDrop`），拖进来的文件只是被读取，不会被移动或删除

## 公式与特殊符号

Markdown 里常见的那几种写法都能用：`$...$` 行内、`$$...$$` 块级，加上化学的 `\ce{...}`。

- **行内公式**：把 `$` 夹在文字里，例如 `质能方程 $E = mc^2$`
- **块级公式**：`$$` 单独成段，居中显示，例如 `$$\frac{a+b}{2}$$`
- **化学式**：`$$\ce{2H2 + O2 -> 2H2O}$$`。元素后的数字变下标、`^` 后是电荷（`SO4^2-`）、`->` 是 `→`、`<=>` / `<->` 是 `⇌`、结尾的 `v` 是沉淀 `↓`
- **特殊符号**：希腊字母、运算符、集合符号、箭头、几何符号都能直接写（`α β γ ≤ ≠ ∞ ∈ ∪ √ ∑ ∫`），也认 LaTeX 命令（`\alpha \le \neq \infty \in \cup \sqrt \sum \int`）

支持的排版能力：上标 `^`、下标 `_`（`x_i^2`、`A_{ij}^{k}`）、分式 `\frac{}{}`、根号 `\sqrt{}` 与 `\sqrt[3]{}`、求和 / 积分等大运算符的上下限 `\sum_{i=1}^{n}` `\int_0^\infty`、向量箭头 `\vec{F}`、间距 `\quad` / `\qquad`。

两点实现上的取舍：

- 预览里的公式**不走 CPUI 的弹性布局**，而是 `ui.canvas(...).paint(...)` 用一个自绘排版器（`src/math.rs`）逐坐标画字：先量一遍每个盒子的宽高和上下伸出量，再按基线把字符、分式线、根号上横线、上下标画上去。弹性布局在宽度不定时会把可收缩元素压扁甚至重叠，`\frac` 和上下标根本排不准
- 字体用 `FontKind::Math`（系统缺数学字体时自动回退 UI 字体），所以个别符号的外观取决于机器上装了什么字体。这是 canvas 自绘的近似排版，不是完整 TeX 引擎，超大公式（嵌套三四层的分式里再套分式）可能略有偏差
- 导出 PDF 时公式转成 **MathML** 交给浏览器的排版引擎，所以 PDF 里的公式是矢量的、可搜索，效果比预览更规整；`\ce{}` 会先解析成上下标结构再转 MathML

## 能打开什么文件

编辑器只打开**文本类 Markdown**，这一层拦在 `document::read_file` 和 `accept_dropped` 两处：

- 扩展名白名单：`.md` / `.markdown` / `.mdown` / `.mkd` / `.mdx` / `.txt`。拖入 PDF、图片、压缩包等其它类型时**不打开**，状态栏提示「`xxx.pdf` 不是 Markdown 文件，没有打开」
- 前 64 KB 里出现 NUL 字节即判定为二进制并拒绝（哪怕扩展名被改成 `.md`），状态栏提示「不是文本文件（含二进制内容）」
- 单文件上限 **4 MB**，超限直接报错而不是硬读进来排版
- 一次拖入多个文件：只打开第一个 Markdown，状态栏说明「另有 N 个 Markdown 文件未打开，忽略了 M 个非 Markdown 文件」

之所以卡这么死，是因为做过一次实测：把一个几 MB 的 PDF 拖进窗口，早先的版本会把它当正文读成几百万个替换字符再送进预览排版，界面直接失去响应。现在这类输入在读取阶段就被挡住，不可能进到渲染。

## 滚动

源码区和预览区各自独立滚动，一格滚轮 = 系统设置的 3 行（`SPI_GETWHEELSCROLLLINES`，本机实测为 3）。

**滚轮不做缓动**：`src/main.rs` 里给两套主题都关掉了 `MotionEffect::Scroll`：

```rust
theme.with_motion_effect(MotionEffect::Scroll, false)
```

cpui 默认会给鼠标滚轮的每一格套一个 0.12 秒的 glide 动画（源码里那段 `// A wheel's notches glide`）。连续滚快时，目标偏移不停被改写，画面只能一直追目标，手感就是「轮子已经转完了、内容还在后面爬」。关掉这一项之后，滚轮位移在同一帧直接落到位（`scroll.offset += delta`），而弹窗、按钮反馈这些动效照旧保留。

要做成更快的滚动，改 Windows 的「每次要滚动以下行数」设置（设置 → 蓝牙和设备 → 鼠标），cpui 每格都按这个值算；编辑器本身不写死行数。

## 两栏同步滚动

滚源码区时预览区跟着走，滚到哪儿看哪儿，改一行右边立刻是同一处。

**只单向跟随**：只有源码区的偏移变了才带动预览。自己拖预览、自己滚预览，源码区不会被拉回去——否则预览根本滚不动（每帧都被拽回原处）。

**对齐按内容，不按百分比**。早期版本用「两栏各滚了百分之几」互相同步，在这份 19 张截图的 `推广.md` 上实测偏差 1–2 个块，越往后越明显：源码里 `![仪表盘](docs/screenshots/01-dashboard.png)` 只有一行，在预览里是 700 像素高的一张图，源码滚过一行，预览得滚过 700 像素才对得上。现在改成两步换算：

1. **源码像素 → 源码行号**（`WrapMap`）。编辑区是等宽字体，一行折成几个视觉行由窗口宽度和字符数决定，能算出来：整行显示宽度（ASCII 记 1、全角记 2、制表符记 4）除以「一行能放多少 ASCII 宽」再向上取整。「一行放多少」不去猜字号，而是用 cpui 给的内容总高反解——总高是 cpui 自己排的，反解出来的值自动跟着字体、字号、窗口宽度走。
2. **源码行号 → 预览高度**。`markdown::parse_indexed` 给出每个顶层块的起始行号，`preview::render_with_tops` 渲染时用 `Response::rect()` 记下每个块的真实 y。行号落在两个块之间就按行号线性插值，落在块内就是块内的比例位置。

两头单独处理：源码滚到顶、滚到底时，预览也严格到顶、到底——这两处最容易看出没对齐，不能交给换算。

**实测数据**（`推广.md`，244 行 / 10,256 字节 / 19 张本地截图，窗口 2578×1558，源码区 `extent 6510 / viewport 1132`，预览 `extent 10478 / viewport 1148`）：

| 场景 | 结果 |
| --- | --- |
| 连滚 10 格 × 3 组 | 左栏顶端是 `![Element Plus](…)` 那张 badge，右栏顶端就是它渲染后的块，同一个元素对齐 |
| 滚到中段 | 左栏 `### 角色 · 菜单 · 按钮权限`，右栏同一标题，偏差在 1 行以内 |
| 滚到底（`offset 5378` = max） | 预览 `offset 9330` = max，两头都到底 |
| 只滚预览 12 格 | 预览动了，源码区 `offset` 不变（调试日志一行都没写），单向性成立 |

**已知边界**：预览比源码「长」的地方（大图多的文档），预览会先滚到底，之后源码区还能继续滚一小段而预览停住。这是两栏内容长度不同的必然结果，除非牺牲对齐去压缩预览，那样反而会错位。

## 快捷键

| 按键 | 作用 |
| --- | --- |
| `Ctrl+O` | 打开文件 |
| `Ctrl+S` | 保存（新文档会弹出另存为） |
| `Ctrl+Shift+S` | 另存为 |
| `Ctrl+P` | 打印预览（预览里再点 `打印` 出纸） |
| `Esc` | 退出打印预览 |
| `Ctrl+Shift+P` | 导出 PDF |
| `Ctrl+B` | 显示 / 隐藏文件列表 |
| `Ctrl+E` | 显示 / 隐藏预览 |

## 运行

```powershell
cargo run                 # 打开内置示例文档（debug，带控制台，方便看 panic）
cargo run -- D:\notes\a.md   # 直接打开指定文件
cargo test                # 解析器与文件读写的单元测试
cargo build --release     # 产物在 target\release\markdown-editor.exe，双击不弹命令窗口
```

命令行传入的文件路径会作为启动时打开的文档。要发给别人的成品用 `.\package.ps1` 出包，见下一节。

## 打包

```powershell
.\package.ps1                  # release 档，产物 dist\markdown-editor.exe
.\package.ps1 -Profile small   # 体积再小一点
.\package.ps1 -Profile tiny -Zip   # 最小 + 打 zip
.\package.ps1 -NoSmoke         # 只出包，不启动
```

脚本做四件事：按指定 profile 构建 → **校验产物是 GUI 子系统** → 复制到 `dist\`（连 README）→ 冒烟启动一次，确认真能起来、且没有控制台窗口。

**双击不弹黑底命令窗口。** `src/main.rs` 第一行：

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
```

release 走 `windows_subsystem = "windows"`，PE 头里的 Subsystem 就是 `WINDOWS_GUI (2)`，Windows 不会再给它分配控制台；debug 构建保留控制台，`cargo run` 时 panic 和 `eprintln!` 照旧看得见。代价是 release 里 `eprintln!` 无处可去——所以启动失败改成写日志 + 弹系统错误框：日志在 `%LOCALAPPDATA%\markdown-editor\error.log`，同时用 `MessageBoxW` 弹出原因，不会出现「双击了但什么都没起来、也没人告诉你为什么」。

体积靠 `Cargo.toml` 的三个 profile 控制，实测（同一份代码、同一台机器）：

| profile | 参数 | exe | zip | 取舍 |
| --- | --- | --- | --- | --- |
| 原始（无优化段） | 默认 | 7.18 MB | — | 对比基线 |
| `release`（默认） | `opt-level=3` `lto="fat"` `codegen-units=1` `strip="symbols"` `panic="abort"` | **5.74 MB** | — | 最快，体积降 20% |
| `small` | 同上，`opt-level="s"` | **4.35 MB** | — | 体积降 39%，渲染略慢 |
| `tiny` | 同上，`opt-level="z"`（依赖也用 `z`） | **3.90 MB** | **2.06 MB** | 体积降 46%，CPU 渲染明显慢 |

四项参数各自省的是什么：`lto="fat"` 把跨 crate 的调用都内联掉，重复代码消失；`codegen-units=1` 让优化器看到整个程序；`strip="symbols"` 剥掉符号表；`panic="abort"` 省掉整套栈展开代码和 `.eh_frame`。

这个界面的每一帧都是 CPU 画的，所以默认给 `release`（`opt-level=3`）而不是体积档；`opt-level="s"/"z"` 换来的是更小的文件、更慢的光栅化。要极限小就用 `tiny`，它能压到 3.90 MB / zip 2.06 MB。

脚本的实测输出：

```
profile : release
产物    : dist\markdown-editor.exe
体积    : 5.74 MB（旧产物 7.18 MB，缩小 20.1%）
子系统  : WINDOWS_GUI (2) — 双击不弹命令窗口
冒烟    : 窗口「package-smoke.md — Markdown 编辑器」起来了，控制台窗口 0 个
```

冒烟不是「启动了就算过」：它会枚举该进程的可见窗口，按窗口类名找 `ConsoleWindowClass` / `CASCADIA_HOSTING_WINDOW_CLASS`，只要有一个就报错——这比人眼看一眼更靠得住。

## 代码结构

| 文件 | 职责 |
| --- | --- |
| `src/main.rs` | 入口：窗口参数、主题、图标、启动 `cpui::run`；`windows_subsystem` 声明与启动失败的错误框 |
| `src/app.rs` | 应用状态与界面：顶栏、文件列表、编辑区、预览分栏、状态栏、文件对话框、拖拽打开、快捷键、导出线程与轮询；两栏同步滚动（`sync_scroll` + `WrapMap`）也在这里 |
| `src/markdown.rs` | `pulldown-cmark` 事件流 → 与 UI 无关的块树 `Block` / `Span`；`parse_indexed` 另外给出每个顶层块的起始行号，供两栏对齐用 |
| `src/preview.rs` | 块树 → CPUI 控件（标题字号、代码块底色、任务列表勾选框、表格、图片等）；`render_with_tops` 同时记下每个块的窗口 y |
| `src/images.rs` | 图片地址解析（相对 / 绝对 / `file://`）、PNG·JPEG·WebP 解码与缓存 |
| `src/math.rs` | 公式：把 `$...$` 里的 TeX 子集与 `\ce{}` 解析成节点树，用 `Painter` 逐坐标排版绘制；另有一套 `to_mathml` 供 PDF 导出 |
| `src/document.rs` | 文件读写（含 UTF-8 BOM）、目录扫描、行列换算、字数统计 |
| `src/i18n.rs` | 界面语言：`Lang{Zh,En}`、`t()` / `tf()` 双语文案取用、`settings.txt` 持久化、系统界面语言检测 |
| `src/export.rs` | Markdown → HTML（内联 A4 打印样式）→ 调用 Edge / Chrome 无头打印成 PDF |
| `src/print.rs` | 打印：同一份 HTML 注入自动 `window.print()`，以 `--kiosk-printing` 交给浏览器直接送默认打印机 |
| `src/pdfview.rs` | 打印预览：用 WinRT `Windows.Data.Pdf` 把导出好的 PDF 逐页渲染成 `cpui::Bitmap`（上限 20 页，1100 像素宽） |
| `src/win.rs` | Windows 下取主窗口客户区尺寸（`GetClientRect`）让布局铺满窗口，以及默认打印机名（`GetDefaultPrinterW`） |
| `build.rs` / `app.rc` | 把 `assets/icon.ico` 编进 exe，作为文件与任务栏图标 |
| `package.ps1` | 打包脚本：按 profile 构建、校验 GUI 子系统、复制到 `dist\`、冒烟启动并检查有没有控制台窗口 |
| `assets/` | 应用图标：`icon.ico`（多尺寸）与 `icon-*.png`；`icon-256.png` 也被编译进窗口图标 |

解析和渲染是分开的：`markdown::parse_indexed` 只产出纯数据结构（块树 + 行号表），方便单测；`preview::render_with_tops` 只负责把它画出来。文本发生变化时按内容比较（`parsed_for`）决定是否重解析，避免每帧重复解析。

## 依赖

- `cpui 0.4.3`（含 `cpui-render`、`cpui-icons`，开启 `png` / `jpeg` / `webp` 解码特性）— CPU 渲染的 GUI 框架
- `pulldown-cmark 0.13.6` — CommonMark 解析
- `windows 0.62` + `windows-future 0.3`（仅 Windows）— 打印预览要用系统自带的 WinRT `Windows.Data.Pdf` 渲染 PDF 页面；`Win32_Globalization` 特性用来读系统界面语言（决定首次启动是中文还是英文）；`Win32_UI_WindowsAndMessaging` 用来在打包成 GUI 程序后弹启动失败的错误框
- `embed-resource 3`（仅构建期）— 把 `.ico` 编进 exe

工具链固定在 `rust-toolchain.toml` 的 1.100.1（`cpui` 需要 edition 2024，MSRV 1.89）。
