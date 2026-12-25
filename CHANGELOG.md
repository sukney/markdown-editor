# 更新记录

## v1.0.1 — 2026-12-25

修导出与打印预览的图片丢失，以及「导出失败」误报。

### 修复

- **导出 / 打印预览丢图**：图片相对路径的基准目录改为当前文档所在目录（与右栏预览一致）。此前用的是侧边栏文件列表的目录，`选择` 换过目录后导出就把图全丢了
- **中文名、带空格的图片名丢图**：Markdown 链接在转 HTML 时会被 URL 编码一次，导出处又编码一次，路径里的 `%` 变成 `%25`。现在先解码再编码，只编码一次
- **「浏览器没有生成 PDF，退出码 0」误报**：Chromium 的 `--print-to-pdf` 是异步写盘，主进程常在文件落盘前就以 0 退出。现在按文件体积稳定判断写完（最多等 8 秒），改名遇到句柄占用会重试，不再把上一次的成品删掉
- 导出超时后收掉整棵浏览器进程树，避免 renderer 残留占住配置目录、导致下一次「秒退」

### 新增

- `%LOCALAPPDATA%\markdown-editor\export.log`：每次尝试的 headless 模式、配置、退出码、耗时、产物大小与 stderr 摘要，失败弹窗直接给出该路径
- 失败文案区分「浏览器秒退、疑似被已运行实例接管」与「浏览器没给原因」
- 回归用例：图片基准跟随文档、中文文件名只编码一次、PDF 延迟落盘仍能等到

### 版本

- `Cargo.toml` 版本号由 `0.1.0` 对齐到 `1.0.1`

## v1.0.0 — 2026-12-24

首个发行版：双栏实时预览、公式渲染、图片显示、代码高亮、导出 PDF、A4 打印预览、拖拽打开、中英双语界面、文件夹列表、多主题与字号。

---

# Changelog (English)

## v1.0.1 — 2026-12-25

Fixes images disappearing from PDF export and print preview, plus a false "export failed" report.

- **Missing images in export / print preview**: relative image paths now resolve against the document's own folder — the same base the preview uses. Previously the sidebar folder was used, so after switching folders every image was dropped from the PDF
- **Images with Chinese or spaced names**: the Markdown link is URL-encoded while converting to HTML and was encoded a second time on export, turning `%` into `%25`. It is now decoded once and encoded once
- **False "the browser did not produce a PDF, exit code 0"**: Chromium's `--print-to-pdf` writes asynchronously, so the main process often exits 0 before the file lands. Success is now decided after the file size stops changing (up to 8 seconds), the rename is retried while a handle is still held, and the previous output is no longer deleted
- After a timeout the whole browser process tree is killed, so a leftover renderer cannot hold the profile and make the next attempt exit instantly
- New `%LOCALAPPDATA%\markdown-editor\export.log` with per-attempt headless flag, profile, exit code, elapsed time, produced size and stderr summary; the failure dialog points at it
- Failure text now separates "the browser exited instantly, probably taken over by a running instance" from "the browser said nothing"

## v1.0.0 — 2026-12-24

First release: side-by-side live preview, math rendering, images, syntax highlighting, PDF export, A4 print preview, drag-and-drop opening, bilingual UI, folder list, themes and font sizes.
