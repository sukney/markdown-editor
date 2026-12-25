# Markdown Editor (Rust + CPUI)

**English** | [中文](README.md)

A Markdown preview/editor for Windows where the entire UI is drawn by [CPUI](https://cpui.io) — an immediate-mode UI framework that rasterizes on the CPU. No GPU, no WebView2, no Electron. Single exe, 5.74 MB, double-click and it runs.

Markdown is parsed with `pulldown-cmark`; math and chemistry are laid out by a small TeX-subset painter and drawn to a canvas.

## Screenshots

Source on the left, live preview on the right — scrolled so both sides show the same place:

![Two-pane editor: source on the left, rendered preview on the right, math and chemistry typeset by CPU](assets/screenshots/formulas.png)

`Ctrl+P` shows the real paper — same pagination, margins and glyphs as the exported PDF:

![Print preview: A4 210×297 mm, 2 pages, rendered page by page with progress](assets/screenshots/print-preview.png)

## Download

| Platform | Binary | Source |
| --- | --- | --- |
| GitHub | [Releases · v1.0.0](https://github.com/sukney/markdown-editor/releases/tag/v1.0.0) | `git clone https://github.com/sukney/markdown-editor.git` |
| Gitee (faster in mainland China) | [Releases · v1.0.0](https://gitee.com/leus/markdown-editor/releases/tag/v1.0.0) | `git clone https://gitee.com/leus/markdown-editor.git` |

Both platforms carry the same two files:

- `markdown-editor.exe` — 5.74 MB, release build, no Rust or .NET runtime needed
- `markdown-editor-tiny.zip` — 2.06 MB, size-first build (3.90 MB exe, slightly slower rasterization)

MIT licensed.

## Features

- **Open / save / save as** — toolbar buttons or `Ctrl+O` / `Ctrl+S` / `Ctrl+Shift+S`
- **Drag and drop** — drop a `.md` file anywhere on the window. Only Markdown extensions (`.md`, `.markdown`, `.mdown`, `.mkd`, `.mdx`, `.txt`) are accepted; a dropped PDF, image or archive is refused with a reason in the status bar instead of being read as text
- **File list** — left pane lists the Markdown files in the current folder; click a row to switch documents
- **Live preview** — headings, emphasis, inline code, links, strikethrough, quotes, ordered/unordered/task lists, fenced code blocks with language labels, tables, rules, **images**, **math and chemistry**
- **Two-pane synced scrolling** — the preview follows the source pane, aligned by source line (not by scroll percentage). Scrolling the preview does not drag the source back
- **Draggable splitter** — resize the panes with the mouse or the arrow keys
- **Print preview** — `Ctrl+P` opens a full-window A4 preview built from the exported PDF, so what you see is what prints
- **PDF export** — `Ctrl+Shift+P` writes an A4 PDF with selectable, searchable text. Progress and elapsed time are shown; failures name the exact step
- **Unsaved-changes guard** — a dot next to the filename, and a prompt before switching documents
- **Dark / light theme** follows the system
- **Bilingual UI** — `EN` / `中文` in the header, switched live, remembered across launches

## Two-pane synced scrolling

Syncing by scroll percentage drifts on real documents: a one-line `![shot](img.png)` in the source is a 700 px image in the preview, so the panes fall 1–2 blocks apart and keep sliding. This editor maps through the source line number instead, in two steps:

1. **Source pixels → source line number** (`WrapMap`). The editor uses a monospace font, so soft wrapping is computable: display width (ASCII = 1, full width = 2, tab = 4) divided by "ASCII cells per line", rounded up. Cells-per-line is not guessed from a font size — it is solved back from the content height CPUI reports, so it tracks font, zoom and window width automatically.
2. **Source line → preview y.** `markdown::parse_indexed` records the starting line of every top-level block; `preview::render_with_tops` records each block's real y via `Response::rect()`. A line between two blocks is interpolated linearly; a line inside a block maps to a proportional position inside it.

Top and bottom are snapped strictly on both sides, because that is where misalignment is most visible.

Measured on a 244-line document with 19 local screenshots: 10 wheel notches × 3 rounds keeps the same element at the top of both panes; at the middle and at the bottom the offset is within one line; scrolling the preview alone leaves the source offset unchanged.

Known limit: when the preview is intrinsically longer than the source (image-heavy documents), the preview reaches its bottom first while the source can still scroll a little. That is unavoidable unless the preview is compressed, which would break alignment instead.

## Math and chemistry

`$…$` inline, `$$…$$` block, `\ce{…}` for chemistry. Supported layout: superscripts and subscripts (`x_i^2`), fractions, square and n-th roots, limits on large operators (`\sum_{i=1}^{n}`, `\int_0^\infty`), vectors, spacing, Greek letters and common relation/arrow/set symbols — both as literals (`α ≤ ∞`) and as LaTeX commands (`\alpha \le \infty`).

Two deliberate trades:

- Formulas in the preview are **not** built from CPUI's flex layout; a small typesetter (`src/math.rs`) measures each box and paints characters, fraction bars and radical rules at explicit coordinates. Flex layout collapses or overlaps shrinkable items when widths are unknown, which never works for `\frac` and scripts.
- The preview draws with `FontKind::Math` and falls back to the UI font, so rarely used glyphs depend on the fonts installed. It is an approximation, not a full TeX engine; very deeply nested constructions can be slightly off.

For PDF export the formulas are converted to **MathML** and handed to the browser, so text in the PDF stays vector, selectable and searchable.

## Print preview and PDF export

Both go through the browser that ships with Windows:

```bat
msedge.exe --headless=new --disable-gpu --no-pdf-header-footer --print-to-pdf="out.pdf" "file:///…/render.html"
```

- No bundled Chromium: the installer stays small at the cost of requiring Edge or Chrome on the machine (`MARKDOWN_EDITOR_BROWSER` can point at a specific executable)
- The preview renders the produced PDF page by page with WinRT `Windows.Data.Pdf` into `cpui::Bitmap` — no third-party PDF library
- Export runs on a background thread; four combinations (`{reused profile, clean profile} × {--headless=new, --headless}`) are tried before failing, so a locked or corrupted profile self-heals
- Export writes `<name>.exporting.pdf` first and only renames on success; a failed run never destroys the previous PDF
- Capped at 20 preview pages (~134 MB of RGBA bitmaps) with a note when the document is longer
- Relative image paths resolve against **the directory of the current document** — the same base the right-hand preview uses — so switching the file list to another folder never turns exported images into broken placeholders; names with Chinese characters or spaces need no escaping
- **A failure tells you why**: the dialog lists each attempt's headless flag, profile, exit code, elapsed time and the browser's first real error, plus the path of `%LOCALAPPDATA%\markdown-editor\export.log`, where every attempt's produced size and stderr summary is appended
- The browser exiting does not mean the PDF is written: Chromium prints asynchronously, so on big documents the main process often exits with code 0 while the file lands a second or two later. Success is decided only after the file size stops changing (up to 8 seconds), and the rename into place is retried while the browser may still hold a handle

## Scroll feel

Wheel scrolling is not eased. CPUI's default `MotionEffect::Scroll` gives every notch a 0.12 s glide, which makes fast scrolling feel laggy. Both themes disable it:

```rust
theme.with_motion_effect(MotionEffect::Scroll, false)
```

The step size follows the Windows "lines per notch" setting; nothing is hard-coded.

## Build and package

```powershell
cargo run                       # runs with the built-in sample document
cargo run -- D:\notes\a.md      # opens a specific file
cargo test
cargo build --release           # target\release\markdown-editor.exe

.\package.ps1                   # release build → dist\markdown-editor.exe
.\package.ps1 -Profile tiny -Zip
```

Rust 1.89+ is required (`rust-toolchain.toml` pins 1.100.1; CPUI needs edition 2024).

The first line of `src/main.rs` keeps release builds from opening a console window:

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
```

`package.ps1` re-reads the PE header and refuses to package anything whose Subsystem is not `WINDOWS_GUI (2)`, then smoke-launches the exe and fails if any console window shows up.

Size comes from the Cargo profiles:

| profile | flags | exe | zip |
| --- | --- | --- | --- |
| default | — | 7.18 MB | — |
| `release` | `opt-level=3` `lto="fat"` `codegen-units=1` `strip="symbols"` `panic="abort"` | **5.74 MB** | — |
| `small` | same, `opt-level="s"` | **4.35 MB** | — |
| `tiny` | same, `opt-level="z"` | **3.90 MB** | **2.06 MB** |

## Code layout

| File | Responsibility |
| --- | --- |
| `src/main.rs` | window setup, theme, icon, `cpui::run`, subsystem declaration and startup error box |
| `src/app.rs` | app state and UI: toolbar, file list, editor, split panes, status bar, dialogs, drag-and-drop, shortcuts, export thread; synced scrolling (`sync_scroll` + `WrapMap`) |
| `src/markdown.rs` | `pulldown-cmark` events → UI-agnostic block tree; `parse_indexed` adds per-block start lines |
| `src/preview.rs` | block tree → CPUI widgets; `render_with_tops` records each block's y |
| `src/images.rs` | image path resolution, PNG/JPEG/WebP decode and cache |
| `src/math.rs` | TeX subset and `\ce{}` parsing, canvas painter, `to_mathml` for PDF |
| `src/document.rs` | file IO (UTF-8 BOM aware), directory scan, line/column math, word count |
| `src/i18n.rs` | `Lang{Zh,En}`, `t()` / `tf()` copy lookup, `settings.txt`, system language detection |
| `src/export.rs` | Markdown → HTML with inline A4 styles → headless Edge/Chrome → PDF |
| `src/print.rs` | printing: same HTML with auto `window.print()`, sent via `--kiosk-printing` |
| `src/pdfview.rs` | print preview: WinRT `Windows.Data.Pdf` → `cpui::Bitmap` |
| `src/win.rs` | client-area size and default printer name on Windows |
| `build.rs` / `app.rc` | embeds `assets/icon.ico` as the file and taskbar icon |
| `package.ps1` | build by profile, verify GUI subsystem, copy to `dist\`, smoke test |

Parsing and rendering are separate: `markdown::parse_indexed` produces pure data (easy to unit test), `preview::render_with_tops` only draws it. The document is re-parsed only when its content actually changes (`parsed_for`).

## Dependencies

- `cpui 0.4.3` (with `cpui-render`, `cpui-icons`, and the `png` / `jpeg` / `webp` decode features) — CPU-rendered GUI
- `pulldown-cmark 0.13.6` — CommonMark parsing
- `windows 0.62` + `windows-future 0.3` (Windows only) — WinRT `Windows.Data.Pdf` for the print preview, `Win32_Globalization` for the system UI language, `Win32_UI_WindowsAndMessaging` for the startup error box
- `embed-resource 3` (build time only) — compiles the `.ico` into the exe

## Known limitations

- The preview does not load `https://` images — only local files (relative, absolute or `file://`). Network images would need an HTTP client, a cache and certificate handling
- Print preview is capped at 20 pages
- Windows only for now; the UI layer is portable in principle, the print and preview paths are not

## License

MIT
