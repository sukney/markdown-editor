//! 应用主体：顶栏、侧栏、编辑区、预览区、状态栏。

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

use cpui::{
    App, Bitmap, Color, FileDialog, FileDialogOutcome, IconName, Response, ScrollMetrics, Shortcut,
    Style, Ui,
};

use crate::document;
use crate::export;
use crate::i18n::{self, Lang};
use crate::images::ImageCache;
use crate::markdown::{self, Block};
use crate::pdfview;
use crate::preview;
use crate::print;

const DIALOG_OPEN: &str = "dialog-open";
const DIALOG_FOLDER: &str = "dialog-folder";
const DIALOG_SAVE: &str = "dialog-save";
const DIALOG_PDF: &str = "dialog-pdf";

/// 顶栏高度。
const HEADER_H: f32 = 54.0;
/// 状态栏高度。
const STATUS_H: f32 = 30.0;

static K_OPEN: LazyLock<Shortcut> = LazyLock::new(|| Shortcut::parse("mod-o").unwrap());
static K_SAVE: LazyLock<Shortcut> = LazyLock::new(|| Shortcut::parse("mod-s").unwrap());
static K_SAVE_AS: LazyLock<Shortcut> = LazyLock::new(|| Shortcut::parse("mod-shift-s").unwrap());
static K_SIDEBAR: LazyLock<Shortcut> = LazyLock::new(|| Shortcut::parse("mod-b").unwrap());
static K_PREVIEW: LazyLock<Shortcut> = LazyLock::new(|| Shortcut::parse("mod-e").unwrap());
/// 打印预览：按真实 PDF 排版逐页看效果，确认后再打印。
static K_PRINT_PREVIEW: LazyLock<Shortcut> = LazyLock::new(|| Shortcut::parse("mod-p").unwrap());
/// 导出 PDF：写成文件。
static K_PDF: LazyLock<Shortcut> = LazyLock::new(|| Shortcut::parse("mod-shift-p").unwrap());
/// 退出打印预览。
static K_CLOSE_PREVIEW: LazyLock<Shortcut> = LazyLock::new(|| Shortcut::parse("esc").unwrap());

/// 打印预览的两种状态：还在生成，或者页面已经渲染好。
enum PrintPreview {
    Rendering,
    Ready {
        pages: Vec<Bitmap>,
        size: (f32, f32),
    },
}

/// 生成打印预览的进度事件：先让浏览器排版成 PDF，再逐页渲染成位图。
enum PreviewEvent {
    /// 已经交给浏览器排版，PDF 还没出来。
    Layout,
    /// 渲染进度：已完成页数 / 总页数。
    Page {
        done: usize,
        total: usize,
    },
    Ready(pdfview::Pages),
    Failed(String),
}

/// 一次性结果弹窗：导出成功给文件位置，失败给原因。
#[derive(Clone)]
struct Notice {
    title: String,
    lines: Vec<String>,
    error: bool,
    /// 成功导出的文件，用来放「打开所在文件夹」按钮。
    reveal: Option<PathBuf>,
}

/// 界面上产生、在帧末统一执行的操作。
enum Action {
    Open,
    OpenFolder,
    Save,
    SaveAs,
    Print,
    PrintPreview,
    ClosePreview,
    ExportPdf,
    LoadFile(PathBuf),
    /// 从系统拖进来的路径，可能是文件，也可能是文件夹。
    Drop(Vec<PathBuf>),
    ToggleSidebar,
    TogglePreview,
    /// 切到另一门界面语言。
    SwitchLang,
}

pub struct MarkdownEditor {
    path: Option<PathBuf>,
    text: String,
    saved_text: String,
    folder: Option<PathBuf>,
    files: Vec<PathBuf>,
    show_sidebar: bool,
    show_preview: bool,
    split: f32,
    /// 上一帧编辑区滚到哪了：用来判断这一帧是用户在滚编辑区（于是带动预览），
    /// 还是预览自己在滚（那就别把它拉回去）。
    editor_scroll: f32,
    blocks: Vec<Block>,
    /// 每个顶层块的起始行号（0 开始），与 `blocks` 一一对应。
    block_lines: Vec<usize>,
    /// 上一帧每个顶层块在窗口里的 y（不可见的块为 `None`），与 `blocks` 一一对应。
    /// 两栏滚动的对齐要把「源码第几行」换算到「预览里的哪个高度」，只能靠这张表。
    block_tops: Vec<Option<f32>>,
    /// 编辑区「行 ↔ 像素」的换算表，窗口宽度或文本变了才重建。
    wrap: WrapMap,
    /// 已解析文本的副本，用来判断是否需要重新解析。
    parsed_for: String,
    words: usize,
    caret: usize,
    status: Option<String>,
    /// 这条状态是失败提示，状态栏用红色显示。
    status_is_error: bool,
    title: String,
    pending_open: bool,
    pending_folder: bool,
    pending_save: bool,
    pending_pdf: bool,
    /// 正在后台打印 PDF 时，结果从这里回来。
    export_rx: Option<Receiver<Result<PathBuf, String>>>,
    /// 这一轮导出是什么时候开始的，用来在状态栏显示已经等了多久。
    export_started: Option<Instant>,
    /// 已经往状态栏写过的秒数，避免每帧重写文字。
    export_seconds: u64,
    /// 正在后台往打印机送内容时，结果从这里回来。
    print_rx: Option<Receiver<Result<(), String>>>,
    /// 打印预览：`Some` 就表示当前整窗都在看预览。
    preview: Option<PrintPreview>,
    /// 正在生成打印预览时，进度从这里回来。
    preview_rx: Option<Receiver<PreviewEvent>>,
    /// 这一轮预览是什么时候开始的，用来显示已用时间。
    preview_started: Option<Instant>,
    /// 预览当前做到哪一步了，直接写给人看。
    preview_stage: String,
    /// 预览渲染进度（已完成页数, 总页数），0/0 表示还在排版。
    preview_pages: (usize, usize),
    /// 结果弹窗：导出成功 / 失败都走它。
    notice: Option<Notice>,
    /// 上一帧的窗口客户区尺寸，用来发现「窗口被拉伸 / 最大化 / 还原」。
    last_client: (f32, f32),
    /// 预览里用到的图片，按路径缓存已解码的位图。
    images: ImageCache,
    /// 界面语言（中文 / English）。
    lang: Lang,
}

/// 欢迎文档：新窗口打开时显示的示例，顺便当功能说明。
fn welcome(lang: Lang) -> &'static str {
    match lang {
        Lang::Zh => WELCOME_ZH,
        Lang::En => WELCOME_EN,
    }
}

const WELCOME_ZH: &str = r#"# 欢迎使用 Markdown 编辑器

这是一个用 **Rust + CPUI** 写成的 Markdown 预览 / 编辑器：界面完全由 CPU 绘制，不需要显卡。

## 可以做什么

- 左侧是文件列表，点开 `打开` 或按 `Ctrl+O` 选择任意 `.md` 文件
- 把 `.md` 文件从资源管理器**拖进窗口**也能直接打开；拖进来的文件夹会成为左侧列表的根目录（其它类型的文件会被拒绝，不会硬塞进编辑器）
- 中间是**源码编辑区**，右侧是**实时预览**，拖动中间的竖线可以调整比例
- `Ctrl+S` 保存，`Ctrl+Shift+S` 另存为，`Ctrl+E` 收起预览，`Ctrl+B` 收起侧栏
- `Ctrl+P` 打开打印预览（看到的就是真纸面），确认后再送默认打印机；`Ctrl+Shift+P` 导出 `.pdf` 文件
- 图片直接写 `![说明](图片路径.png)`，相对路径按当前文档所在目录算

## Markdown 支持情况

| 语法 | 是否支持 |
| --- | --- |
| 标题、段落、强调 | 支持 |
| 有序 / 无序列表 | 支持 |
| 任务列表 | 支持 |
| 引用 | 支持 |
| 代码块 | 支持 |
| 表格 | 支持 |
| 图片（png / jpg / webp） | 支持 |
| 公式（`$...$` / `$$...$$`、`\ce{}`） | 支持 |

> 提示：把这段示例改掉，或者打开你自己的笔记试试。

## 公式与特殊符号

行内公式用单个 `$` 包住：质能方程 $E = mc^2$，圆面积 $S = \pi r^2$，加速度 $a = \frac{F}{m}$。

块级公式用 `$$` 单独成段：

$$\sum_{i=1}^{n} i = \frac{n(n+1)}{2}$$

$$\int_{0}^{\infty} e^{-x^2} dx = \frac{\sqrt{\pi}}{2}$$

物理：

$$F = G\frac{m_1 m_2}{r^2} \qquad E_k = \frac{1}{2}mv^2 \qquad \vec{F} = m\vec{a}$$

化学用 `\ce{}` 包裹，元素后的数字自动变下标，`->` 是箭头、`<=>` 是可逆、结尾 `v` 是沉淀：

$$\ce{2H2 + O2 -> 2H2O}$$

$$\ce{SO4^2- + Ba^2+ -> BaSO4 v}$$

特殊符号可以直接写（α β γ ∑ ∫ √ ≤ ≠ ∞），也可以写命令（`\alpha \sum \le \neq \infty`）：

$$\pm \mp \times \div \cdot \leq \geq \neq \approx \propto \infty \partial \nabla \in \cup \cap \forall \exists \emptyset$$

```rust
fn main() {
    println!("Hello, CPUI!");
}
```

1. 第一步：打开一个 Markdown 文件
2. 第二步：左边写作，右边看效果
3. 第三步：`Ctrl+S` 保存

- [x] 已完成：即时模式界面
- [ ] 待办：换成你自己的文档
"#;

const WELCOME_EN: &str = r#"# Welcome to the Markdown Editor

A Markdown preview / editor written in **Rust + CPUI**: everything on screen is drawn by the CPU, no GPU needed.

## What you can do

- The left side is the file list: click `Open` or press `Ctrl+O` to pick any `.md` file
- You can also **drag a `.md` file** from Explorer onto the window; a dropped folder becomes the root of the file list (other file types are refused instead of being shoved into the editor)
- The middle is the **source editor**, the right side is the **live preview**; drag the divider to change the split
- `Ctrl+S` saves, `Ctrl+Shift+S` saves as, `Ctrl+E` hides the preview, `Ctrl+B` hides the sidebar
- `Ctrl+P` opens the print preview (what you see is the real paper), then send it to the default printer; `Ctrl+Shift+P` exports a `.pdf`
- Images are written as `![caption](picture.png)`; relative paths resolve against the document's folder

## Markdown support

| Syntax | Supported |
| --- | --- |
| Headings, paragraphs, emphasis | yes |
| Ordered / unordered lists | yes |
| Task lists | yes |
| Block quotes | yes |
| Code blocks | yes |
| Tables | yes |
| Images (png / jpg / webp) | yes |
| Math (`$...$` / `$$...$$`, `\ce{}`) | yes |

> Tip: edit this sample, or open one of your own notes.

## Math and special symbols

Inline math goes between single `$`: mass–energy $E = mc^2$, circle area $S = \pi r^2$, acceleration $a = \frac{F}{m}$.

Block math uses `$$` on its own lines:

$$\sum_{i=1}^{n} i = \frac{n(n+1)}{2}$$

$$\int_{0}^{\infty} e^{-x^2} dx = \frac{\sqrt{\pi}}{2}$$

Physics:

$$F = G\frac{m_1 m_2}{r^2} \qquad E_k = \frac{1}{2}mv^2 \qquad \vec{F} = m\vec{a}$$

Chemistry goes inside `\ce{}`: digits after an element become subscripts, `->` is an arrow, `<=>` is reversible, a trailing `v` is a precipitate:

$$\ce{2H2 + O2 -> 2H2O}$$

$$\ce{SO4^2- + Ba^2+ -> BaSO4 v}$$

Special symbols can be typed directly (α β γ ∑ ∫ √ ≤ ≠ ∞) or written as commands (`\alpha \sum \le \neq \infty`):

$$\pm \mp \times \div \cdot \leq \geq \neq \approx \propto \infty \partial \nabla \in \cup \cap \forall \exists \emptyset$$

```rust
fn main() {
    println!("Hello, CPUI!");
}
```

1. Step one: open a Markdown file
2. Step two: write on the left, watch on the right
3. Step three: `Ctrl+S` to save

- [x] Done: immediate-mode UI
- [ ] Todo: replace this with your own document
"#;

impl MarkdownEditor {
    pub fn new(initial: Option<PathBuf>, lang: Lang) -> Self {
        let mut app = Self {
            path: None,
            text: welcome(lang).to_string(),
            saved_text: welcome(lang).to_string(),
            folder: None,
            files: Vec::new(),
            show_sidebar: true,
            show_preview: true,
            split: 560.0,
            blocks: Vec::new(),
            block_lines: Vec::new(),
            block_tops: Vec::new(),
            wrap: WrapMap::default(),
            parsed_for: String::new(),
            words: 0,
            caret: 0,
            status: None,
            status_is_error: false,
            title: String::new(),
            pending_open: false,
            pending_folder: false,
            pending_save: false,
            pending_pdf: false,
            export_rx: None,
            export_started: None,
            export_seconds: 0,
            print_rx: None,
            preview: None,
            preview_rx: None,
            preview_started: None,
            preview_stage: String::new(),
            preview_pages: (0, 0),
            notice: None,
            last_client: (0.0, 0.0),
            editor_scroll: 0.0,
            images: ImageCache::default(),
            lang,
        };
        if let Some(path) = initial {
            app.load(path);
        }
        app
    }

    fn is_dirty(&self) -> bool {
        self.text != self.saved_text
    }

    /// 更新状态栏文字。
    fn set_status(&mut self, text: impl Into<String>) {
        self.status = Some(text.into());
        self.status_is_error = false;
    }

    /// 失败提示：状态栏用红色显示，避免被当成普通信息划过去。
    fn set_error(&mut self, text: impl Into<String>) {
        self.status = Some(text.into());
        self.status_is_error = true;
    }

    fn display_name(&self) -> String {
        let name = match &self.path {
            Some(path) => document::file_name(path),
            None => i18n::t(self.lang, "未命名.md", "Untitled.md").to_string(),
        };
        // 顶栏一行放不下过长的文件名，超长时保留尾部。
        let mut chars: Vec<char> = name.chars().collect();
        if chars.len() > 30 {
            let tail: String = chars.split_off(chars.len() - 29).into_iter().collect();
            return format!("…{tail}");
        }
        name
    }

    fn reparse(&mut self) {
        let (blocks, lines) = markdown::parse_indexed(&self.text);
        self.blocks = blocks;
        self.block_lines = lines;
        // 块数变了就先清空位置表，重新渲染那一帧会按新块数填回来。
        self.block_tops.clear();
        self.block_tops.resize(self.blocks.len(), None);
        self.words = document::word_count(&self.text);
        self.parsed_for = self.text.clone();
    }

    fn load(&mut self, path: PathBuf) {
        let lang = self.lang;
        if self.is_dirty() {
            self.status = Some(
                i18n::t(
                    lang,
                    "当前文档有未保存的修改，请先保存（Ctrl+S）",
                    "This document has unsaved changes — save it first (Ctrl+S)",
                )
                .to_string(),
            );
            return;
        }
        match document::read_file(&path, lang) {
            Ok(text) => {
                self.saved_text = text.clone();
                self.text = text;
                self.caret = 0;
                self.folder = path.parent().map(|p| p.to_path_buf());
                if let Some(dir) = &self.folder {
                    self.files = document::scan_folder(dir);
                }
                self.path = Some(path.clone());
                // 换了文档就清掉图片缓存：相对路径的含义变了，同名文件也可能是别的图。
                self.images = ImageCache::default();
                self.reparse();
                self.status = Some(i18n::tf(
                    lang,
                    || format!("已打开 {}", document::file_name(&path)),
                    || format!("Opened {}", document::file_name(&path)),
                ));
            }
            Err(err) => {
                self.status = Some(i18n::tf(
                    lang,
                    || format!("打开失败：{err}"),
                    || format!("Could not open: {err}"),
                ))
            }
        }
    }

    fn save(&mut self, ui: &mut Ui<'_>, as_new: bool) {
        if as_new || self.path.is_none() {
            let name = self.display_name();
            let mut dialog = FileDialog::save_file()
                .file_name(name)
                .filter("Markdown", &["md", "markdown"]);
            if let Some(dir) = &self.folder {
                dialog = dialog.directory(dir.clone());
            }
            ui.show_file_dialog(DIALOG_SAVE, dialog);
            self.pending_save = true;
            return;
        }
        if let Some(path) = self.path.clone() {
            self.write_to(path);
        }
    }

    fn write_to(&mut self, path: PathBuf) {
        let lang = self.lang;
        match document::write_file(&path, &self.text) {
            Ok(()) => {
                self.saved_text = self.text.clone();
                self.folder = path.parent().map(|p| p.to_path_buf());
                if let Some(dir) = &self.folder {
                    self.files = document::scan_folder(dir);
                }
                self.status = Some(i18n::tf(
                    lang,
                    || format!("已保存 {}", document::file_name(&path)),
                    || format!("Saved {}", document::file_name(&path)),
                ));
                self.path = Some(path);
            }
            Err(err) => {
                self.status = Some(i18n::tf(
                    lang,
                    || format!("保存失败：{err}"),
                    || format!("Could not save: {err}"),
                ))
            }
        }
    }

    fn poll_dialogs(&mut self, ui: &mut Ui<'_>) {
        let lang = self.lang;
        if self.pending_open {
            if let Some(outcome) = ui.file_dialog_outcome(DIALOG_OPEN) {
                self.pending_open = false;
                match outcome {
                    FileDialogOutcome::Chosen(paths) => {
                        if let Some(path) = paths.first().cloned() {
                            self.load(path);
                        }
                    }
                    FileDialogOutcome::Unavailable => {
                        self.status = Some(
                            i18n::t(
                                lang,
                                "系统文件对话框不可用",
                                "System file dialog is not available",
                            )
                            .into(),
                        )
                    }
                    FileDialogOutcome::Cancelled => {}
                    _ => {}
                }
            }
        }
        if self.pending_folder {
            if let Some(outcome) = ui.file_dialog_outcome(DIALOG_FOLDER) {
                self.pending_folder = false;
                if let FileDialogOutcome::Chosen(paths) = outcome {
                    if let Some(dir) = paths.first().cloned() {
                        self.files = document::scan_folder(&dir);
                        self.status = Some(i18n::tf(
                            lang,
                            || format!("{} 个 Markdown 文件", self.files.len()),
                            || format!("{} Markdown files", self.files.len()),
                        ));
                        self.folder = Some(dir);
                    }
                }
            }
        }
        if self.pending_save {
            if let Some(outcome) = ui.file_dialog_outcome(DIALOG_SAVE) {
                self.pending_save = false;
                match outcome {
                    FileDialogOutcome::Chosen(paths) => {
                        if let Some(mut path) = paths.first().cloned() {
                            if path.extension().is_none() {
                                path.set_extension("md");
                            }
                            self.write_to(path);
                        }
                    }
                    FileDialogOutcome::Unavailable => {
                        self.status = Some(
                            i18n::t(
                                lang,
                                "系统文件对话框不可用",
                                "System file dialog is not available",
                            )
                            .into(),
                        )
                    }
                    FileDialogOutcome::Cancelled => {}
                    _ => {}
                }
            }
        }
        if self.pending_pdf {
            if let Some(outcome) = ui.file_dialog_outcome(DIALOG_PDF) {
                self.pending_pdf = false;
                match outcome {
                    FileDialogOutcome::Chosen(paths) => {
                        if let Some(mut path) = paths.first().cloned() {
                            if path.extension().is_none() {
                                path.set_extension("pdf");
                            }
                            self.start_export(path);
                        }
                    }
                    FileDialogOutcome::Unavailable => {
                        self.status = Some(
                            i18n::t(
                                lang,
                                "系统文件对话框不可用",
                                "System file dialog is not available",
                            )
                            .into(),
                        )
                    }
                    FileDialogOutcome::Cancelled => {}
                    _ => {}
                }
            }
        }
    }

    /// 打印 / 导出时用的文档标题（文件名去扩展名，没有文件就用「未命名」）。
    fn doc_title(&self) -> String {
        self.path
            .as_ref()
            .map(|path| {
                path.file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_else(|| self.display_name())
            })
            .unwrap_or_else(|| i18n::t(self.lang, "未命名", "Untitled").to_string())
    }

    /// 图片相对路径的基准目录。
    ///
    /// 必须和预览用的是同一个：预览按**文档自己所在目录**解析，而侧边栏的 `folder`
    /// 是「用户挑的文件列表根」，打开过一个别的文件夹之后两者就不是一个目录了。
    /// 早先导出按 `folder` 解析，于是出现「右栏预览有图、打印预览和 PDF 里全空白」。
    fn image_base(&self) -> Option<PathBuf> {
        self.path
            .as_ref()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
            .or_else(|| self.folder.clone())
    }

    /// 打印 PDF 交给后台线程，界面不会因此卡住。
    fn start_export(&mut self, target: PathBuf) {
        if self.export_rx.is_some() {
            return;
        }
        let lang = self.lang;
        let source = self.text.clone();
        let title = self.doc_title();
        let base_dir = self.image_base();
        let (tx, rx) = std::sync::mpsc::channel();
        self.export_rx = Some(rx);
        self.export_started = Some(std::time::Instant::now());
        self.export_seconds = 0;
        self.set_status(i18n::tf(
            lang,
            || {
                format!(
                    "正在导出 {}…（图多的文档要几十秒，导出期间可以先别关窗口）",
                    document::file_name(&target)
                )
            },
            || {
                format!(
                    "Exporting {}… (image-heavy documents take a while; keep the window open)",
                    document::file_name(&target)
                )
            },
        ));
        std::thread::spawn(move || {
            let result = export::export_pdf(&source, &title, base_dir.as_deref(), &target, lang)
                .map(|()| target);
            let _ = tx.send(result);
        });
    }

    fn export(&mut self, ui: &mut Ui<'_>) {
        let lang = self.lang;
        if self.export_rx.is_some() {
            self.set_status(i18n::t(
                lang,
                "正在导出 PDF，请稍候…",
                "Already exporting a PDF, please wait…",
            ));
            return;
        }
        let target = match &self.path {
            Some(path) => export::suggested_path(path),
            None => {
                let mut dialog = FileDialog::save_file()
                    .file_name(i18n::t(lang, "未命名.pdf", "Untitled.pdf"))
                    .filter("PDF", &["pdf"]);
                if let Some(dir) = &self.folder {
                    dialog = dialog.directory(dir.clone());
                }
                ui.show_file_dialog(DIALOG_PDF, dialog);
                self.pending_pdf = true;
                return;
            }
        };
        self.start_export(target);
    }

    /// 打开打印预览：先在后台把当前文档导成临时 PDF，再逐页渲染成位图。
    /// 预览用的就是真正会被打印的那份 PDF，所以页数、分页、页边距都对得上。
    fn open_preview(&mut self) {
        if self.preview_rx.is_some() || matches!(self.preview, Some(PrintPreview::Ready { .. })) {
            return;
        }
        let lang = self.lang;
        if self.export_rx.is_some() || self.print_rx.is_some() {
            self.set_status(i18n::t(
                lang,
                "正在导出 / 打印，稍等一下再看预览",
                "Busy exporting / printing — try the preview again in a moment",
            ));
            return;
        }
        let source = self.text.clone();
        let title = self.doc_title();
        let base_dir = self.image_base();
        self.preview = Some(PrintPreview::Rendering);
        self.preview_started = Some(Instant::now());
        self.preview_stage = i18n::t(lang, "正在排版成 PDF…", "Laying out the PDF…").to_string();
        self.preview_pages = (0, 0);
        self.set_status(i18n::t(
            lang,
            "正在生成打印预览…",
            "Building the print preview…",
        ));
        let (tx, rx) = std::sync::mpsc::channel();
        self.preview_rx = Some(rx);
        std::thread::spawn(move || {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let dir = std::env::temp_dir().join(format!("markdown-editor-preview-{stamp}"));
            let pdf = dir.join("preview.pdf");
            // 排版阶段的进度先发一次，界面才能立刻从「正在排版」开始计时。
            if tx.send(PreviewEvent::Layout).is_err() {
                return;
            }
            let progress_tx = tx.clone();
            let result = export::export_pdf(&source, &title, base_dir.as_deref(), &pdf, lang)
                .and_then(|()| {
                    pdfview::render_pages_with(
                        &pdf,
                        |done, total| {
                            let _ = progress_tx.send(PreviewEvent::Page { done, total });
                        },
                        lang,
                    )
                });
            let _ = std::fs::remove_dir_all(&dir);
            let _ = match result {
                Ok(pages) => tx.send(PreviewEvent::Ready(pages)),
                Err(message) => tx.send(PreviewEvent::Failed(message)),
            };
        });
    }

    /// 预览生成完就换成真页面，失败就退回编辑界面并说明原因。
    fn poll_preview(&mut self, ui: &mut Ui<'_>) {
        let Some(rx) = &self.preview_rx else {
            return;
        };
        let lang = self.lang;
        // 一帧里可能攒了好几个进度事件，全部取完再画。
        loop {
            match rx.try_recv() {
                Ok(PreviewEvent::Layout) => {
                    self.preview_stage =
                        i18n::t(lang, "正在排版成 PDF…", "Laying out the PDF…").to_string();
                }
                Ok(PreviewEvent::Page { done, total }) => {
                    self.preview_pages = (done, total);
                    self.preview_stage = i18n::tf(
                        lang,
                        || format!("正在渲染第 {done}/{total} 页"),
                        || format!("Rendering page {done}/{total}"),
                    );
                }
                Ok(PreviewEvent::Ready(pages)) => {
                    self.preview_rx = None;
                    self.preview_started = None;
                    let total = pages.pages.len();
                    self.preview = Some(PrintPreview::Ready {
                        pages: pages.pages,
                        size: pages.size,
                    });
                    self.set_status(if total >= pdfview::MAX_PAGES {
                        i18n::tf(
                            lang,
                            || format!("只渲染了前 {total} 页，后面还有"),
                            || format!("Only the first {total} pages are rendered"),
                        )
                    } else {
                        String::new()
                    });
                    return;
                }
                Ok(PreviewEvent::Failed(message)) => {
                    self.preview_rx = None;
                    self.preview_started = None;
                    self.preview = None;
                    self.set_error(i18n::tf(
                        lang,
                        || format!("打印预览失败：{message}"),
                        || format!("Print preview failed: {message}"),
                    ));
                    self.notice = Some(Notice {
                        title: i18n::t(lang, "打印预览失败", "Print preview failed").to_string(),
                        lines: message.lines().map(str::to_string).collect(),
                        error: true,
                        reveal: None,
                    });
                    return;
                }
                Err(TryRecvError::Empty) => {
                    ui.request_repaint_after(std::time::Duration::from_millis(200));
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    self.preview_rx = None;
                    self.preview_started = None;
                    self.preview = None;
                    self.set_error(i18n::t(
                        lang,
                        "预览生成中断",
                        "Preview generation was interrupted",
                    ));
                    return;
                }
            }
        }
    }

    /// 关掉预览，把位图内存一起放掉。
    fn close_preview(&mut self) {
        self.preview = None;
        self.preview_rx = None;
    }

    /// 把这篇文章送进默认打印机。走浏览器排版，所以版式和导出 PDF 完全一致。
    fn start_print(&mut self) {
        let lang = self.lang;
        if self.print_rx.is_some() {
            self.set_status(i18n::t(lang, "正在打印，请稍候…", "Printing, please wait…"));
            return;
        }
        if self.export_rx.is_some() {
            self.set_status(i18n::t(
                lang,
                "正在导出 PDF，等这一步结束再打印",
                "A PDF export is running — print after it finishes",
            ));
            return;
        }
        let source = self.text.clone();
        let title = self.doc_title();
        let base_dir = self.image_base();
        self.set_status(match crate::win::default_printer() {
            Some(name) => i18n::tf(
                lang,
                || format!("正在送到打印机「{name}」…"),
                || format!("Sending to printer \"{name}\"…"),
            ),
            None => i18n::t(
                lang,
                "没找到默认打印机，先试着发送…",
                "No default printer found — trying anyway…",
            )
            .to_string(),
        });
        let (tx, rx) = std::sync::mpsc::channel();
        self.print_rx = Some(rx);
        std::thread::spawn(move || {
            let result = print::print_document(&source, &title, base_dir.as_deref(), lang);
            let _ = tx.send(result);
        });
    }

    /// 打印结束（浏览器关窗）后把结果写进状态栏。
    fn poll_print(&mut self, ui: &mut Ui<'_>) {
        let Some(rx) = &self.print_rx else {
            return;
        };
        let lang = self.lang;
        match rx.try_recv() {
            Ok(Ok(())) => {
                self.print_rx = None;
                self.set_status(match crate::win::default_printer() {
                    Some(name) => i18n::tf(
                        lang,
                        || format!("已发送到打印机「{name}」"),
                        || format!("Sent to printer \"{name}\""),
                    ),
                    None => i18n::t(lang, "已发送到默认打印机", "Sent to the default printer")
                        .to_string(),
                });
            }
            Ok(Err(message)) => {
                self.print_rx = None;
                self.set_status(message);
            }
            Err(TryRecvError::Empty) => {
                ui.request_repaint_after(std::time::Duration::from_millis(200));
            }
            Err(TryRecvError::Disconnected) => {
                self.print_rx = None;
                self.set_status(i18n::t(lang, "打印中断", "Printing was interrupted"));
            }
        }
    }

    /// 后台导出结束就把结果弹出来：成功给文件位置，失败给原因。
    fn poll_export(&mut self, ui: &mut Ui<'_>) {
        let Some(rx) = &self.export_rx else {
            return;
        };
        let lang = self.lang;
        match rx.try_recv() {
            Ok(Ok(path)) => {
                self.export_rx = None;
                let seconds = self
                    .export_started
                    .take()
                    .map(|started| started.elapsed().as_secs())
                    .unwrap_or(0);
                self.export_seconds = 0;
                let size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
                let name = document::file_name(&path);
                self.set_status(i18n::tf(
                    lang,
                    || format!("已导出 {name}（{}，用时 {seconds} 秒）", human_size(size)),
                    || format!("Exported {name} ({}, {seconds}s)", human_size(size)),
                ));
                self.notice = Some(Notice {
                    title: i18n::tf(
                        lang,
                        || format!("已导出 {name}"),
                        || format!("Exported {name}"),
                    ),
                    lines: vec![
                        path.display().to_string(),
                        i18n::tf(
                            lang,
                            || format!("{} · 用时 {seconds} 秒", human_size(size)),
                            || format!("{} · {seconds}s", human_size(size)),
                        ),
                    ],
                    error: false,
                    reveal: Some(path),
                });
            }
            Ok(Err(message)) => {
                self.export_rx = None;
                self.export_started = None;
                self.export_seconds = 0;
                self.set_error(i18n::tf(
                    lang,
                    || format!("导出失败：{message}"),
                    || format!("Export failed: {message}"),
                ));
                self.notice = Some(Notice {
                    title: i18n::t(lang, "导出失败", "Export failed").to_string(),
                    lines: message.lines().map(str::to_string).collect(),
                    error: true,
                    reveal: None,
                });
            }
            Err(TryRecvError::Empty) => {
                // 导出要跑几十秒，状态栏把已用时间滚起来，
                // 否则用户看到一行不动的字会以为软件死了。
                let waited = self
                    .export_started
                    .map(|started| started.elapsed().as_secs())
                    .unwrap_or(0);
                if waited > self.export_seconds {
                    self.export_seconds = waited;
                    self.set_status(i18n::tf(
                        lang,
                        || format!("正在导出 PDF… 已用 {waited} 秒"),
                        || format!("Exporting PDF… {waited}s elapsed"),
                    ));
                }
                ui.request_repaint_after(std::time::Duration::from_millis(200));
            }
            Err(TryRecvError::Disconnected) => {
                self.export_rx = None;
                self.export_started = None;
                self.export_seconds = 0;
                self.set_error(i18n::t(
                    lang,
                    "导出中断：后台线程没有返回结果",
                    "Export interrupted: the background thread returned nothing",
                ));
                self.notice =
                    Some(Notice {
                        title: i18n::t(lang, "导出失败", "Export failed").to_string(),
                        lines: vec![i18n::t(
                        lang,
                        "后台线程没有返回结果，导出被中断",
                        "The background thread returned nothing, so the export was interrupted",
                    )
                    .to_string()],
                        error: true,
                        reveal: None,
                    });
            }
        }
    }

    fn hotkeys(&self, ui: &Ui<'_>, action: &mut Option<Action>) {
        if ui.shortcut_pressed(*K_OPEN) {
            *action = Some(Action::Open);
        } else if ui.shortcut_pressed(*K_SAVE_AS) {
            *action = Some(Action::SaveAs);
        } else if ui.shortcut_pressed(*K_SAVE) {
            *action = Some(Action::Save);
        } else if ui.shortcut_pressed(*K_PDF) {
            *action = Some(Action::ExportPdf);
        } else if ui.shortcut_pressed(*K_PRINT_PREVIEW) {
            *action = Some(Action::PrintPreview);
        } else if ui.shortcut_pressed(*K_SIDEBAR) {
            *action = Some(Action::ToggleSidebar);
        } else if ui.shortcut_pressed(*K_PREVIEW) {
            *action = Some(Action::TogglePreview);
        }
    }

    fn apply(&mut self, action: Option<Action>, ui: &mut Ui<'_>) {
        match action {
            None => {}
            Some(Action::Open) => {
                ui.show_file_dialog(
                    DIALOG_OPEN,
                    FileDialog::open_file().filter("Markdown", &["md", "markdown", "mdx", "txt"]),
                );
                self.pending_open = true;
            }
            Some(Action::OpenFolder) => {
                ui.show_file_dialog(DIALOG_FOLDER, FileDialog::open_folder());
                self.pending_folder = true;
            }
            Some(Action::Save) => self.save(ui, false),
            Some(Action::SaveAs) => self.save(ui, true),
            Some(Action::ExportPdf) => self.export(ui),
            Some(Action::Print) => self.start_print(),
            Some(Action::PrintPreview) => self.open_preview(),
            Some(Action::ClosePreview) => self.close_preview(),
            Some(Action::LoadFile(path)) => self.load(path),
            Some(Action::Drop(paths)) => self.accept_dropped(paths),
            Some(Action::ToggleSidebar) => self.show_sidebar = !self.show_sidebar,
            Some(Action::TogglePreview) => self.show_preview = !self.show_preview,
            Some(Action::SwitchLang) => {
                self.switch_lang();
                // 本帧的文案已经按旧语言画完了，动作在这一帧末尾才处理，
                // 不主动要一帧的话，界面会停在“新旧文案混在一起”的画面。
                ui.request_repaint();
            }
        }
    }

    /// 切到另一门语言：记住选择，并在还停在欢迎文档时把示例也换成对应语言。
    fn switch_lang(&mut self) {
        self.lang = self.lang.toggled();
        i18n::save_lang(self.lang);
        // 只有「没打开任何文件、正文还是那份欢迎示例」时才替换，
        // 用户自己的文档一个字都不动。
        let untouched_welcome = self.path.is_none()
            && (self.text == welcome(Lang::Zh) || self.text == welcome(Lang::En));
        if untouched_welcome {
            let text = welcome(self.lang).to_string();
            self.text = text.clone();
            self.saved_text = text;
            self.caret = 0;
            self.images = ImageCache::default();
            self.reparse();
        }
        // 标题、状态栏文字下一帧会按新语言重画；标题缓存要清掉才会重新 set_title。
        self.title.clear();
        self.status = None;
        self.status_is_error = false;
    }

    /// 处理从系统拖进来的路径：文件夹设为文件列表根，Markdown 文件直接打开。
    fn accept_dropped(&mut self, paths: Vec<PathBuf>) {
        let lang = self.lang;
        let mut folders: Vec<PathBuf> = Vec::new();
        let mut files: Vec<PathBuf> = Vec::new();
        for path in paths {
            if path.is_dir() {
                folders.push(path);
            } else {
                files.push(path);
            }
        }

        if let Some(dir) = folders.into_iter().next() {
            self.files = document::scan_folder(&dir);
            self.status = Some(i18n::tf(
                lang,
                || format!("{} 个 Markdown 文件", self.files.len()),
                || format!("{} Markdown files", self.files.len()),
            ));
            self.folder = Some(dir);
        }

        if files.is_empty() {
            if self.folder.is_some() {
                return;
            }
            self.status = Some(
                i18n::t(
                    lang,
                    "拖入 .md 文件或文件夹才能打开",
                    "Drop a .md file or a folder to open it",
                )
                .into(),
            );
            return;
        }

        // 只认 Markdown：PDF、图片、压缩包这些拖进来一律不打开，
        // 否则二进制内容会被当成正文几百兆地排版，界面直接卡死。
        let markdown: Vec<PathBuf> = files
            .iter()
            .filter(|path| document::is_markdown(path))
            .cloned()
            .collect();
        if markdown.is_empty() {
            let names: Vec<String> = files
                .iter()
                .take(3)
                .map(|path| document::file_name(path))
                .collect();
            let more = files.len().saturating_sub(names.len());
            let list = if more > 0 {
                i18n::tf(
                    lang,
                    || format!("{} 等 {} 个文件", names.join("、"), files.len()),
                    || format!("{} and {} files in total", names.join(", "), files.len()),
                )
            } else {
                names.join(i18n::t(lang, "、", ", "))
            };
            self.status = Some(i18n::tf(
                lang,
                || {
                    format!(
                        "「{list}」不是 Markdown 文件，没有打开（支持 .md / .markdown / .mdx / .txt）"
                    )
                },
                || {
                    format!(
                        "\"{list}\" is not a Markdown file, so it was not opened (supported: .md / .markdown / .mdx / .txt)"
                    )
                },
            ));
            return;
        }

        let path = markdown[0].clone();
        let skipped_markdown = markdown.len() - 1;
        let skipped_other = files.len() - markdown.len();

        self.load(path.clone());
        // 没打开成功（例如当前文档有未保存改动被拦下）就保留它自己的提示。
        if self.path.as_deref() != Some(path.as_path()) {
            return;
        }
        let mut notes: Vec<String> = Vec::new();
        if skipped_markdown > 0 {
            notes.push(i18n::tf(
                lang,
                || format!("另有 {skipped_markdown} 个 Markdown 文件未打开"),
                || format!("{skipped_markdown} more Markdown files were not opened"),
            ));
        }
        if skipped_other > 0 {
            notes.push(i18n::tf(
                lang,
                || format!("忽略了 {skipped_other} 个非 Markdown 文件"),
                || format!("ignored {skipped_other} non-Markdown files"),
            ));
        }
        if !notes.is_empty() {
            let extra = i18n::tf(
                lang,
                || format!("（{}）", notes.join("，")),
                || format!(" ({})", notes.join(", ")),
            );
            self.status = Some(match self.status.take() {
                Some(text) => format!("{text}{extra}"),
                None => extra,
            });
        }
    }

    /// 文件被拖到窗口上方时，把正文区换成整块的拖放提示。
    fn drop_hint(&self, ui: &mut Ui<'_>, height: f32) {
        let theme = ui.theme();
        let lang = self.lang;
        ui.container(
            Style::column()
                .w_fill()
                .h(height)
                .max_h(height)
                .items_center()
                .justify_center()
                .overflow_hidden()
                .bg(theme.background.alpha(0.92)),
        )
        .children(|ui| {
            ui.container(
                Style::column()
                    .p(28)
                    .gap(10)
                    .items_center()
                    .rounded(12)
                    .border(2.0, theme.accent)
                    .bg(theme.surface),
            )
            .children(|ui| {
                ui.icon(IconName::FileMarkdown).text_color(theme.accent);
                ui.text(i18n::t(lang, "松开鼠标即可打开", "Release to open"))
                    .font_medium();
                ui.text(i18n::t(
                    lang,
                    "支持 .md / .markdown 文件，也支持拖入文件夹",
                    "Accepts .md / .markdown files, and folders too",
                ))
                .text_sm()
                .muted();
            });
        });
    }

    fn header(&mut self, ui: &mut Ui<'_>, action: &mut Option<Action>, width: f32) {
        let theme = ui.theme();
        let lang = self.lang;
        let name = self.display_name();
        let dirty = self.is_dirty();
        let sidebar = self.show_sidebar;
        let preview = self.show_preview;
        ui.container(
            Style::row()
                .w(width)
                .h(HEADER_H)
                .px(12)
                .items_center()
                .gap(8.0)
                .overflow_hidden()
                .bg(theme.surface),
        )
        // 窗口没有系统标题栏了，顶栏空白处按住就能拖动窗口。
        .drag_window()
        .children(|ui| {
            // 左段：文件名与工具栏。宽度留出右侧窗口按钮区还有富余，避免把按钮挤出窗口。
            ui.container(
                Style::row()
                    .w((width - 176.0).max(160.0))
                    .h(HEADER_H)
                    .items_center()
                    .gap(8.0)
                    .overflow_hidden(),
            )
            .children(|ui| {
            // 文件名与未保存标记。
            ui.text(name).font_medium().truncate();
            if dirty {
                ui.text("●").text_sm().text_color(theme.warning);
            }
            ui.vertical_separator();
            {
                if ui
                    .button(i18n::t(lang, "打开", "Open"))
                    .small()
                    .icon(IconName::FolderOpen)
                    .clicked()
                {
                    *action = Some(Action::Open);
                }
                if ui
                    .button(i18n::t(lang, "保存", "Save"))
                    .small()
                    .primary()
                    .icon(IconName::Save)
                    .clicked()
                {
                    *action = Some(Action::Save);
                }
                if ui
                    .button(i18n::t(lang, "另存为", "Save as"))
                    .small()
                    .icon_only()
                    .icon(IconName::Download)
                    .tooltip(i18n::t(
                        lang,
                        "另存为（Ctrl+Shift+S）",
                        "Save as (Ctrl+Shift+S)",
                    ))
                    .clicked()
                {
                    *action = Some(Action::SaveAs);
                }
                let exporting = self.export_rx.is_some();
                let printing = self.print_rx.is_some() || self.preview_rx.is_some();
                if ui
                    .button(if printing {
                        i18n::t(lang, "预览中", "Preparing")
                    } else {
                        i18n::t(lang, "打印", "Print")
                    })
                    .small()
                    .icon(IconName::Printer)
                    .disabled(printing || exporting)
                    .tooltip(i18n::t(
                        lang,
                        "打印预览（Ctrl+P）",
                        "Print preview (Ctrl+P)",
                    ))
                    .clicked()
                {
                    *action = Some(Action::PrintPreview);
                }
                if ui
                    .button(if exporting {
                        format!("{} {}s", i18n::t(lang, "导出中", "PDF"), self.export_seconds)
                    } else {
                        "PDF".to_string()
                    })
                    .small()
                    .icon(IconName::FileText)
                    .disabled(exporting)
                    .tooltip(if exporting {
                        i18n::tf(
                            lang,
                            || {
                                format!(
                                    "正在后台导出 PDF，已用 {} 秒。导出完成会在这里给出文件大小和耗时",
                                    self.export_seconds
                                )
                            },
                            || {
                                format!(
                                    "Exporting the PDF in the background, {}s elapsed. The size and time will be shown when it finishes",
                                    self.export_seconds
                                )
                            },
                        )
                    } else {
                        i18n::t(
                            lang,
                            "导出 PDF 文件（Ctrl+Shift+P）",
                            "Export a PDF file (Ctrl+Shift+P)",
                        )
                        .to_string()
                    })
                    .clicked()
                {
                    *action = Some(Action::ExportPdf);
                }
                ui.vertical_separator();
                // 语言切换：按钮上写的是「另一门语言」，点一下切过去。
                if ui
                    .button(self.lang.switch_label())
                    .small()
                    .ghost()
                    .tooltip(self.lang.switch_tooltip())
                    .clicked()
                {
                    *action = Some(Action::SwitchLang);
                }
                ui.vertical_separator();
                if ui
                    .button(i18n::t(lang, "侧栏", "Files"))
                    .small()
                    .icon_only()
                    .icon(if sidebar {
                        IconName::SidebarCollapsed
                    } else {
                        IconName::Sidebar
                    })
                    .tooltip(if sidebar {
                        i18n::t(lang, "隐藏文件列表（Ctrl+B）", "Hide the file list (Ctrl+B)")
                    } else {
                        i18n::t(lang, "显示文件列表（Ctrl+B）", "Show the file list (Ctrl+B)")
                    })
                    .clicked()
                {
                    *action = Some(Action::ToggleSidebar);
                }
                if ui
                    .button(i18n::t(lang, "预览", "Preview"))
                    .small()
                    .icon_only()
                    .icon(if preview { IconName::EyeOff } else { IconName::Eye })
                    .tooltip(if preview {
                        i18n::t(lang, "只看编辑（Ctrl+E）", "Editor only (Ctrl+E)")
                    } else {
                        i18n::t(lang, "显示预览（Ctrl+E）", "Show the preview (Ctrl+E)")
                    })
                    .clicked()
                {
                    *action = Some(Action::TogglePreview);
                }
            }
            ui.vertical_separator();
            // 自绘标题栏的窗口按钮。
            let maximized = ui.window_maximized();
            if ui
                .button(i18n::t(lang, "最小化", "Minimize"))
                .small()
                .icon_only()
                .icon(IconName::Minus)
                .tooltip(i18n::t(lang, "最小化", "Minimize"))
                .clicked()
            {
                ui.minimize_window();
            }
            if ui
                .button(if maximized {
                    i18n::t(lang, "还原", "Restore")
                } else {
                    i18n::t(lang, "最大化", "Maximize")
                })
                .small()
                .icon_only()
                .icon(if maximized {
                    IconName::WindowRestore
                } else {
                    IconName::WindowMaximize
                })
                .tooltip(if maximized {
                    i18n::t(lang, "还原", "Restore")
                } else {
                    i18n::t(lang, "最大化", "Maximize")
                })
                .clicked()
            {
                ui.set_window_maximized(!maximized);
            }
            if ui
                .button(i18n::t(lang, "关闭", "Close"))
                .small()
                .icon_only()
                .icon(IconName::Close)
                .tooltip(i18n::t(lang, "关闭", "Close"))
                .clicked()
            {
                ui.close_window();
            }
            });
        });
    }

    fn body(
        &mut self,
        ui: &mut Ui<'_>,
        action: &mut Option<Action>,
        height: f32,
        avail_width: f32,
    ) {
        // 主体按剩余高度定死，内容再长也只在自己的格子里滚，不会把状态栏顶出窗口。
        ui.container(
            Style::row()
                .w_fill()
                .h(height)
                .max_h(height)
                .overflow_hidden(),
        )
        .children(|ui| {
            // 窗口窄到放不下三栏时先把侧栏收起来，保证编辑区和预览区都够宽。
            let sidebar_shown = self.show_sidebar && !(self.show_preview && avail_width < 900.0);
            if sidebar_shown {
                self.sidebar(ui, action);
                ui.vertical_separator();
            }
            if self.show_preview && avail_width >= 620.0 {
                // 两侧最少 240 / 220，窄窗口也不会把预览挤到窗口外面去。
                let sidebar = if sidebar_shown { 231.0 } else { 0.0 };
                let room = (avail_width - sidebar).max(320.0);
                let mut split = self.split.clamp(240.0, (room - 220.0).max(240.0));
                // 预览栏的宽度这里自己算：`ui.available_width()` 在 resizable 的第二栏里
                // 拿不到本栏的宽度，段落会按整个窗口宽度折行，窗口一窄文字就溢出到窗口外。
                const SPLIT_BAR: f32 = 6.0;
                let preview_width = (avail_width - sidebar - split - SPLIT_BAR).max(120.0);
                let mut editor_area: Option<Response> = None;
                let mut preview_area: Option<Response> = None;
                {
                    let Self {
                        text,
                        blocks,
                        block_tops,
                        caret,
                        images,
                        path,
                        folder,
                        lang,
                        ..
                    } = self;
                    let lang = *lang;
                    // 图片相对地址按当前文档所在目录解析；还没保存过的文档退到侧边栏目录。
                    // 这一条必须和 `image_base()` 一致，否则预览有图、导出的 PDF 里没图。
                    let base = path
                        .as_ref()
                        .and_then(|p| p.parent())
                        .map(Path::to_path_buf)
                        .or_else(|| folder.clone());
                    ui.resizable(&mut split)
                        .min(240.0)
                        .min_rest(220.0)
                        .first(|ui| editor_area = editor_panel(ui, text, caret, height))
                        .second(|ui| {
                            preview_area = preview_panel(
                                ui,
                                blocks,
                                block_tops,
                                images,
                                base.as_deref(),
                                height,
                                preview_width,
                                lang,
                            )
                        });
                }
                self.split = split;
                // 编辑区滚动时把预览带到同一处内容（按源码行号对齐），用户自己拖预览
                // 不反向拉编辑区。
                if let (Some(editor), Some(preview)) = (editor_area, preview_area) {
                    self.sync_scroll(ui, &editor, &preview);
                }
            } else {
                // 太窄就只留编辑区，把宽度全给文字，避免预览被裁掉一半。
                editor_panel(ui, &mut self.text, &mut self.caret, height);
            }
        });
    }

    fn sidebar(&mut self, ui: &mut Ui<'_>, action: &mut Option<Action>) {
        let theme = ui.theme();
        let lang = self.lang;
        let folder_name = match &self.folder {
            Some(dir) => document::file_name(dir),
            None => i18n::t(lang, "未选择文件夹", "No folder").to_string(),
        };
        let current = self.path.clone();
        let files = std::mem::take(&mut self.files);
        let has_files = !files.is_empty();
        ui.scroll()
            .w(230)
            .h_fill()
            .bg(theme.surface)
            .children(|ui| {
                ui.container(
                    Style::row()
                        .w_fill()
                        .px(12)
                        .py(10)
                        .gap(8)
                        .items_center()
                        .justify_between(),
                )
                .children(|ui| {
                    ui.icon(IconName::FolderOpen)
                        .size(14)
                        .text_color(theme.muted_foreground);
                    ui.text(folder_name).text_sm().muted().truncate();
                    ui.spacer();
                    if ui
                        .button(i18n::t(lang, "选择", "Pick"))
                        .small()
                        .ghost()
                        .clicked()
                    {
                        *action = Some(Action::OpenFolder);
                    }
                });
                if !has_files {
                    ui.container(Style::column().w_fill().px(12).py(6))
                        .children(|ui| {
                            ui.text(i18n::t(
                                lang,
                                "这个文件夹里还没有 Markdown 文件",
                                "No Markdown files in this folder yet",
                            ))
                            .text_sm()
                            .muted();
                        });
                }
                for path in &files {
                    let name = document::file_name(path);
                    let active = current.as_deref() == Some(path.as_path());
                    let row = ui.container(
                        Style::row()
                            .w_fill()
                            .px(12)
                            .py(7)
                            .gap(8)
                            .items_center()
                            .rounded(6)
                            .bg(if active {
                                theme.accent.alpha(0.14)
                            } else {
                                theme.surface.alpha(0.0)
                            }),
                    );
                    let (_, response) = row
                        .hover(move |style| style.bg(theme.muted))
                        .children_with_response(|ui| {
                            let icon = ui.icon(IconName::FileMarkdown).size(14);
                            let _ = if active {
                                icon.text_color(theme.accent)
                            } else {
                                icon.text_color(theme.muted_foreground)
                            };
                            let text = ui.text(name).text_sm();
                            let _ = if active {
                                text.text_color(theme.accent)
                            } else {
                                text
                            };
                        });
                    if response.clicked() {
                        *action = Some(Action::LoadFile(path.clone()));
                    }
                }
            });
        self.files = files;
    }

    /// 打印预览：整窗换成「A4 纸面」视图，确认后再打印。
    fn preview_screen(
        &mut self,
        ui: &mut Ui<'_>,
        action: &mut Option<Action>,
        width: f32,
        height: f32,
    ) {
        let theme = ui.theme();
        let lang = self.lang;
        let body_h = (height - HEADER_H).max(0.0);
        let status = self.status.clone().unwrap_or_default();
        let printing = self.print_rx.is_some();
        let (pages, paper) = match &self.preview {
            Some(PrintPreview::Ready { pages, size }) => (
                Some(pages.clone()),
                i18n::tf(
                    lang,
                    || {
                        format!(
                            "共 {} 页 · A4 {:.0}×{:.0} mm",
                            pages.len(),
                            mm(size.0),
                            mm(size.1)
                        )
                    },
                    || {
                        format!(
                            "{} pages · A4 {:.0}×{:.0} mm",
                            pages.len(),
                            mm(size.0),
                            mm(size.1)
                        )
                    },
                ),
            ),
            _ => {
                // 顶栏只报「在生成」，具体第几步、等了多久、进度条都在正文中央，
                // 否则同一句话会在两个地方各说一遍。
                (
                    None,
                    i18n::t(lang, "预览生成中…", "Building the preview…").to_string(),
                )
            }
        };

        ui.container(
            Style::column()
                .w(width)
                .h(height)
                .overflow_hidden()
                .bg(theme.background),
        )
        .children(|ui| {
            ui.container(
                Style::row()
                    .w(width)
                    .h(HEADER_H)
                    .px(12)
                    .items_center()
                    .gap(10)
                    .overflow_hidden()
                    .bg(theme.surface),
            )
            .drag_window()
            .children(|ui| {
                ui.text(i18n::t(lang, "打印预览", "Print preview"))
                    .font_medium();
                ui.text(paper).text_sm().muted();
                if self.is_dirty() {
                    // 预览用的是编辑器里的文本，不是磁盘上的旧文件，得说清楚。
                    ui.text(i18n::t(lang, "含未保存改动", "Includes unsaved edits"))
                        .text_sm()
                        .text_color(theme.accent);
                }
                if pages.is_some() && !status.is_empty() {
                    // 生成过程中顶栏已经在报「第几页 / 已用几秒」，再挂一条状态文字只会重复。
                    ui.text(status)
                        .text_sm()
                        .text_color(theme.accent)
                        .truncate();
                }
                ui.vertical_separator();
                if ui
                    .button(if printing {
                        i18n::t(lang, "打印中", "Printing")
                    } else {
                        i18n::t(lang, "打印", "Print")
                    })
                    .small()
                    .primary()
                    .icon(IconName::Printer)
                    .disabled(pages.is_none() || printing)
                    .tooltip(i18n::t(
                        lang,
                        "发送到默认打印机",
                        "Send to the default printer",
                    ))
                    .clicked()
                {
                    *action = Some(Action::Print);
                }
                if ui
                    .button(i18n::t(lang, "关闭预览", "Close preview"))
                    .small()
                    .icon(IconName::Close)
                    .tooltip(i18n::t(lang, "回到编辑（Esc）", "Back to editing (Esc)"))
                    .clicked()
                {
                    *action = Some(Action::ClosePreview);
                }
                ui.vertical_separator();
                // 整窗都在看预览时，也得能收窗口。
                let maximized = ui.window_maximized();
                if ui
                    .button(i18n::t(lang, "最小化", "Minimize"))
                    .small()
                    .icon_only()
                    .icon(IconName::Minus)
                    .tooltip(i18n::t(lang, "最小化", "Minimize"))
                    .clicked()
                {
                    ui.minimize_window();
                }
                if ui
                    .button(if maximized {
                        i18n::t(lang, "还原", "Restore")
                    } else {
                        i18n::t(lang, "最大化", "Maximize")
                    })
                    .small()
                    .icon_only()
                    .icon(if maximized {
                        IconName::WindowRestore
                    } else {
                        IconName::WindowMaximize
                    })
                    .tooltip(if maximized {
                        i18n::t(lang, "还原", "Restore")
                    } else {
                        i18n::t(lang, "最大化", "Maximize")
                    })
                    .clicked()
                {
                    ui.set_window_maximized(!maximized);
                }
                if ui
                    .button(i18n::t(lang, "关闭", "Close"))
                    .small()
                    .icon_only()
                    .icon(IconName::Close)
                    .tooltip(i18n::t(lang, "关闭窗口", "Close the window"))
                    .clicked()
                {
                    ui.close_window();
                }
            });

            ui.scroll().w(width).h(body_h).children(|ui| {
                ui.container(Style::column().w(width).py(18).gap(12).items_center())
                    .children(|ui| match &pages {
                        None => {
                            ui.icon(IconName::Loader)
                                .size(26)
                                .text_color(theme.muted_foreground);
                            let waited = self
                                .preview_started
                                .map(|started| started.elapsed().as_secs())
                                .unwrap_or(0);
                            let stage = if self.preview_stage.is_empty() {
                                i18n::t(lang, "正在准备打印预览…", "Preparing the print preview…")
                                    .to_string()
                            } else {
                                self.preview_stage.clone()
                            };
                            ui.text(stage).text_sm().muted();
                            ui.text(i18n::tf(
                                lang,
                                || format!("已用 {waited} 秒"),
                                || format!("{waited}s elapsed"),
                            ))
                            .text_sm()
                            .muted();
                            // 有总页数就画一条细进度条，没有就只说还在排版。
                            if self.preview_pages.1 > 0 {
                                let total = self.preview_pages.1 as f32;
                                let done = self.preview_pages.0 as f32;
                                let ratio = (done / total).clamp(0.0, 1.0);
                                let bar_w = 320.0_f32;
                                ui.container(
                                    Style::row()
                                        .w(bar_w)
                                        .h(6.0)
                                        .rounded(3)
                                        .bg(theme.muted.alpha(0.25)),
                                )
                                .children(|ui| {
                                    if ratio > 0.0 {
                                        ui.container(
                                            Style::row()
                                                .w(bar_w * ratio)
                                                .h(6.0)
                                                .rounded(3)
                                                .bg(theme.accent),
                                        );
                                    }
                                });
                                ui.text(i18n::tf(
                                    lang,
                                    || {
                                        format!(
                                            "{} / {} 页",
                                            self.preview_pages.0, self.preview_pages.1
                                        )
                                    },
                                    || {
                                        format!(
                                            "page {} / {}",
                                            self.preview_pages.0, self.preview_pages.1
                                        )
                                    },
                                ))
                                .text_sm()
                                .muted();
                            }
                        }
                        Some(pages) => {
                            // 纸面宽度：窗口越宽页面越大，但不超过 780，免得一页顶满屏。
                            let room = (width - 140.0).max(260.0).min(780.0);
                            for (index, page) in pages.iter().enumerate() {
                                let (pw, ph) = page.size();
                                let (pw, ph) = (pw.max(1) as f32, ph.max(1) as f32);
                                let scale = (room / pw).min(1.0).max(0.05);
                                let (dw, dh) = (pw * scale, ph * scale);
                                ui.container(
                                    Style::column()
                                        .w(dw)
                                        .h(dh)
                                        .rounded(2)
                                        .border(1.0, theme.border)
                                        .bg(cpui::Color::hex(0xffffff)),
                                )
                                .children(|ui| {
                                    ui.image(page).size(dw, dh);
                                });
                                ui.text(i18n::tf(
                                    lang,
                                    || format!("第 {} 页 / {}", index + 1, pages.len()),
                                    || format!("page {} / {}", index + 1, pages.len()),
                                ))
                                .text_sm()
                                .muted();
                            }
                        }
                    });
            });
        });
    }

    fn status_bar(&self, ui: &mut Ui<'_>) {
        let theme = ui.theme();
        let lang = self.lang;
        let (line, column) = document::line_col(&self.text, self.caret);
        let location = match &self.path {
            Some(path) => path.display().to_string(),
            None => i18n::t(lang, "未保存的新文档", "Unsaved new document").to_string(),
        };
        let status = self.status.clone();
        let lines = self.text.split('\n').count();
        let words = self.words;
        ui.container(
            Style::row()
                .w_fill()
                .h(STATUS_H)
                .px(12)
                .gap(14)
                .items_center()
                .overflow_hidden()
                .bg(theme.surface),
        )
        .children(|ui| {
            ui.text(i18n::tf(
                lang,
                || format!("行 {} 列 {}", line + 1, column + 1),
                || format!("Line {}, Col {}", line + 1, column + 1),
            ))
            .text_sm()
            .muted();
            ui.text(i18n::tf(
                lang,
                || format!("共 {lines} 行"),
                || format!("{lines} lines"),
            ))
            .text_sm()
            .muted();
            ui.text(i18n::tf(
                lang,
                || format!("{words} 字"),
                || format!("{words} words"),
            ))
            .text_sm()
            .muted();
            if let Some(status) = status {
                let color = if self.status_is_error {
                    theme.danger
                } else {
                    theme.accent
                };
                ui.text(status).text_sm().text_color(color);
            }
            ui.text(location).text_sm().muted().truncate();
            if std::env::var("MD_SIZE_LOG").is_ok() {
                // 量尺：逻辑 100x20，用来在截图里定位状态栏与绘制缩放。
                ui.container(Style::row().w(100.0).h(20.0).bg(cpui::Color::hex(0xff00ff)));
            }
        });
    }
}

impl App for MarkdownEditor {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if self.parsed_for != self.text {
            self.reparse();
        }

        self.poll_dialogs(ui);
        self.poll_export(ui);
        self.poll_print(ui);
        self.poll_preview(ui);

        let mut action: Option<Action> = None;
        // 结果弹窗开着时只认它自己的按键，编辑类快捷键与拖放都先让开。
        if self.notice.is_some() && ui.shortcut_pressed(*K_CLOSE_PREVIEW) {
            self.notice = None;
        }
        // 看预览时不响应编辑类快捷键（打开 / 保存 / 切换分栏都没意义）。
        if self.preview.is_none() && self.notice.is_none() {
            self.hotkeys(ui, &mut action);
        }

        // 从系统拖入文件夹或文件。
        if action.is_none() && self.preview.is_none() && self.notice.is_none() {
            let dropped = ui.dropped_files();
            if !dropped.is_empty() {
                action = Some(Action::Drop(dropped.to_vec()));
            }
        }

        let title = format!(
            "{}{} — {}",
            self.display_name(),
            if self.is_dirty() { " *" } else { "" },
            i18n::t(self.lang, "Markdown 编辑器", "Markdown Editor")
        );
        if title != self.title {
            ui.set_title(&title);
            self.title = title;
        }

        let theme = ui.theme();
        // 窗口被拉大或最大化后，布局要跟着窗口走，否则界面只占左上角一块。
        // 两路尺寸取大者：
        // - `ui.window_size()` 是这一帧真正能画到的画布（逻辑像素），按它布局绝不会溢出被裁；
        // - 系统客户区尺寸能在 cpui 还没换 surface 时提前知道新尺寸。
        // 客户区更大说明本帧画布偏小，顺手催一帧重绘，让 surface 也跟上。
        let surface = ui.window_size();
        let mut layout_width = surface.0.max(1.0);
        let mut layout_height = surface.1.max(1.0);
        // 客户区是物理像素，而 UI 的布局单位是逻辑像素（绘制时会按屏幕缩放放大），
        // 所以这里要除以缩放因子，让内容正好铺满窗口，也不会在右侧溢出被裁。
        let scale = {
            let s = ui.scale_factor();
            if s.is_finite() && s > 0.1 { s } else { 1.0 }
        };
        let mut client = None;
        let mut stale = false;
        if let Some((width, height)) = crate::win::client_size() {
            let (cw, ch) = (width / scale, height / scale);
            client = Some((cw, ch));
            if cw > layout_width + 1.0 || ch > layout_height + 1.0 {
                layout_width = layout_width.max(cw);
                layout_height = layout_height.max(ch);
                stale = true;
            }
        }
        let window_width = client.map_or(layout_width * scale, |(cw, _)| cw * scale);
        let window_height = client.map_or(layout_height * scale, |(_, ch)| ch * scale);
        // 窗口自带标题栏（decorations: false），内容从窗口顶开始，高度也直接用满。
        layout_height = layout_height.max(HEADER_H + STATUS_H);
        let body_height = (layout_height - HEADER_H - STATUS_H).max(0.0);
        // 尺寸变化时 cpui 会自己重排，这里只记下新尺寸并催一次整帧重绘，
        // 免得画面停在旧布局上——窗口放大后内容缩在左上角，缩小后内容被裁掉。
        // 只有尺寸真的变了才催，否则每帧重绘会空转。
        if (self.last_client.0 - window_width).abs() > 0.5
            || (self.last_client.1 - window_height).abs() > 0.5
        {
            self.last_client = (window_width, window_height);
            ui.set_title(&self.title);
            stale = true;
        }
        if stale {
            // 本帧画布还小于真实客户区：内容先按大尺寸排满，再要一帧让 surface 跟上。
            ui.request_repaint();
        }
        // 根容器按客户区尺寸铺开，内部只用整数个固定段，多余的高度全部给正文。
        let dropping = ui.files_hovering();
        if let Some(notice) = self.notice.clone() {
            // 结果提示整窗显示：叠层在 cpui 里定位不可靠，整窗最稳，也最醒目。
            let (close, reveal) =
                notice_screen(ui, &notice, layout_width, layout_height, self.lang);
            if let Some(path) = reveal {
                reveal_in_explorer(&path);
            }
            if close {
                self.notice = None;
            }
        } else if self.preview.is_some() {
            // 整窗交给打印预览，编辑器先不画（位图页面是重活，别两边一起画）。
            self.preview_screen(ui, &mut action, layout_width, layout_height);
            if action.is_none() && ui.shortcut_pressed(*K_CLOSE_PREVIEW) {
                action = Some(Action::ClosePreview);
            }
        } else {
            ui.container(
                Style::column()
                    .w(layout_width)
                    .h(layout_height)
                    .overflow_hidden()
                    .bg(theme.background),
            )
            .children(|ui| {
                self.header(ui, &mut action, layout_width);
                if dropping {
                    self.drop_hint(ui, body_height);
                } else {
                    self.body(ui, &mut action, body_height, layout_width);
                }
                self.status_bar(ui);
            });
        }

        self.apply(action, ui);
    }
}

/// PDF 页面尺寸（96 dpi 像素）换算成毫米，只是为了让顶栏显示得像纸。
fn mm(pixels: f32) -> f32 {
    pixels * 25.4 / 96.0
}

/// 给状态栏看的大小写法：1.7 MB / 860 KB / 512 B。
fn human_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let value = bytes as f64;
    if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.0} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

/// 结果页：整窗显示导出成功 / 失败，卡片居中。
/// 成功给文件位置（可打开所在文件夹），失败给原因，都是多行可读的。
/// 返回（是否点了「好」，是否点了「打开所在文件夹」及目标文件）。
fn notice_screen(
    ui: &mut Ui<'_>,
    notice: &Notice,
    width: f32,
    height: f32,
    lang: Lang,
) -> (bool, Option<PathBuf>) {
    let theme = ui.theme();
    let mut close = false;
    let mut reveal: Option<PathBuf> = None;
    let accent = if notice.error {
        theme.danger
    } else {
        theme.accent
    };
    let card_width = (width - 240.0).clamp(360.0, 720.0);
    let body_height = (height - HEADER_H).max(0.0);

    ui.container(
        Style::column()
            .w(width)
            .h(height)
            .overflow_hidden()
            .bg(theme.background),
    )
    .children(|ui| {
        // 顶栏：窗口还能拖、能最小化、能关。
        ui.container(
            Style::row()
                .w(width)
                .h(HEADER_H)
                .px(12)
                .items_center()
                .gap(10)
                .overflow_hidden()
                .bg(theme.surface),
        )
        .drag_window()
        .children(|ui| {
            ui.text(if notice.error {
                i18n::t(lang, "操作没有完成", "That did not work")
            } else {
                i18n::t(lang, "导出完成", "Export finished")
            })
            .font_medium();
            let maximized = ui.window_maximized();
            if ui
                .button(i18n::t(lang, "最小化", "Minimize"))
                .small()
                .icon_only()
                .icon(IconName::Minus)
                .tooltip(i18n::t(lang, "最小化", "Minimize"))
                .clicked()
            {
                ui.minimize_window();
            }
            if ui
                .button(if maximized {
                    i18n::t(lang, "还原", "Restore")
                } else {
                    i18n::t(lang, "最大化", "Maximize")
                })
                .small()
                .icon_only()
                .icon(if maximized {
                    IconName::WindowRestore
                } else {
                    IconName::WindowMaximize
                })
                .tooltip(if maximized {
                    i18n::t(lang, "还原", "Restore")
                } else {
                    i18n::t(lang, "最大化", "Maximize")
                })
                .clicked()
            {
                ui.set_window_maximized(!maximized);
            }
            if ui
                .button(i18n::t(lang, "关闭", "Close"))
                .small()
                .icon_only()
                .icon(IconName::Close)
                .tooltip(i18n::t(lang, "关闭窗口", "Close the window"))
                .clicked()
            {
                ui.close_window();
            }
        });

        ui.container(
            Style::column()
                .w(width)
                .h(body_height)
                .overflow_hidden()
                .justify_center()
                .bg(theme.background),
        )
        .children(|ui| {
            ui.container(Style::row().w(width).justify_center())
                .children(|ui| {
                    ui.container(
                        Style::column()
                            .w(card_width)
                            .max_w(card_width)
                            .p(26.0)
                            .gap(16.0)
                            .rounded(14.0)
                            .bg(theme.surface)
                            .border(1.0, accent.alpha(0.55))
                            .shadow(28.0, 8.0, Color::hex(0x000000).alpha(0.45)),
                    )
                    .children(|ui| {
                        // 顶部一行：圆底图标 + 标题 + 一句人话说明这件事的结果。
                        ui.container(Style::row().w_fill().gap(14.0).items_center())
                            .children(|ui| {
                                ui.container(
                                    Style::row()
                                        .w(44.0)
                                        .h(44.0)
                                        .rounded(22.0)
                                        .center()
                                        .bg(accent.alpha(0.14)),
                                )
                                .children(|ui| {
                                    ui.icon(if notice.error {
                                        IconName::Warning
                                    } else {
                                        IconName::Check
                                    })
                                    .size(22)
                                    .text_color(accent);
                                });
                                ui.container(Style::column().gap(4.0)).children(|ui| {
                                    ui.text(notice.title.clone()).font_medium();
                                    ui.text(if notice.error {
                                        i18n::t(
                                            lang,
                                            "这份 PDF 没有写进去，原来的文件没被改动。",
                                            "The PDF was not written; the old file is untouched.",
                                        )
                                    } else {
                                        i18n::t(
                                            lang,
                                            "PDF 已经写进磁盘，可以直接打开或发出去。",
                                            "The PDF is on disk now — open it or send it.",
                                        )
                                    })
                                    .text_sm()
                                    .muted();
                                });
                            });

                        for (index, line) in notice.lines.iter().enumerate() {
                            // 成功时第一条是完整路径，用等宽字体，一眼能看出是路径。
                            let is_path = index == 0 && notice.reveal.is_some();
                            let text = ui
                                .text(line.clone())
                                .text_sm()
                                .text_color(theme.foreground)
                                .truncate();
                            if is_path {
                                text.mono();
                            }
                        }

                        ui.container(Style::row().w_fill().gap(8.0).justify_end())
                            .children(|ui| {
                                if let Some(path) = &notice.reveal {
                                    let path = path.clone();
                                    if ui
                                        .button(i18n::t(lang, "打开所在文件夹", "Show in folder"))
                                        .small()
                                        .icon(IconName::FolderOpen)
                                        .clicked()
                                    {
                                        reveal = Some(path);
                                    }
                                }
                                if ui
                                    .button(i18n::t(lang, "好", "OK"))
                                    .small()
                                    .primary()
                                    .clicked()
                                {
                                    close = true;
                                }
                            });
                    });
                });
        });
    });

    (close, reveal)
}

/// 在资源管理器里选中这个文件（从「打开所在文件夹」按钮来）。
fn reveal_in_explorer(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}

/// 编辑区滚动时，把预览区带到同一处内容。
///
/// 只认「编辑区这一帧动过」：用户自己拖预览的滚动条时编辑区偏移没变，这里什么都不做，
/// 否则预览会被每帧拉回去，滚不动。
///
/// 对齐不用「两栏各滚了百分之几」——那不看内容：源码里一行可能是一张几百像素高的图，
/// 编辑区滚过一行，预览得滚过几百像素才对得上，按比例只会越滚越偏。这里把编辑区顶部
/// 换算成源码行号，再用预览里每个顶层块的真实 y 把行号插值成高度。
impl MarkdownEditor {
    /// 编辑区滚动时，把预览区带到同一处内容。
    ///
    /// 只认「编辑区这一帧动过」：用户自己拖预览的滚动条时编辑区偏移没变，这里什么都不做，
    /// 否则预览会被每帧拉回去，滚不动。
    ///
    /// 对齐不用「两栏各滚了百分之几」——那不看内容：源码里一行可能是一张几百像素高的图，
    /// 编辑区滚过一行，预览得滚过几百像素才对得上，按比例只会越滚越偏。这里把编辑区顶部
    /// 换算成源码行号，再用预览里每个顶层块的真实 y 把行号插值成高度。
    fn sync_scroll(&mut self, ui: &mut Ui<'_>, editor: &Response, preview: &Response) {
        let Some(em) = ui.scroll_metrics(editor) else {
            return;
        };
        let moved = (em.offset - self.editor_scroll).abs() > 0.5;
        self.editor_scroll = em.offset;
        if !moved {
            return;
        }
        let Some(pm) = ui.scroll_metrics(preview) else {
            return;
        };
        let max = em.max_offset();
        let target = if em.offset <= 0.5 || max <= 0.5 {
            0.0
        } else if em.offset >= max - 0.5 {
            // 两头最容易看出没对齐：编辑区到顶/到底，预览也严格到顶/到底。
            pm.max_offset()
        } else {
            let line = self.editor_top_line(ui, editor, &em);
            self.preview_offset_for(ui, preview, &pm, line)
        };
        let target = target.clamp(0.0, pm.max_offset());
        // 差得很少就别写，省得一格滚轮抖两下。
        if (pm.offset - target).abs() > 1.0 {
            ui.set_scroll_offset(preview, target);
            // 偏移请求要到下一帧才落到预览区上，这里补一帧，滚动才不会只走一半。
            ui.request_repaint();
        }
    }

    /// 编辑区这一屏顶部在第几行（0 开始，带小数）。
    ///
    /// 不能按「滚了多少像素 ÷ 平均行高」算：源码一行折成几个视觉行取决于它多长，
    /// 图片多、长段落多的文档里平均行高会差出 6%，滚到后半段能偏八九行。这里用
    /// [`WrapMap`]：每行折几行是真按字符宽度算的，像素到行号就对得上了。
    fn editor_top_line(&mut self, ui: &mut Ui<'_>, editor: &Response, em: &ScrollMetrics) -> f32 {
        // 行高用光标那一行的真实高度（cpui 算的），比「总高 ÷ 总行数」准。
        let line_h = ui
            .text_selection(editor)
            .map(|selection| selection.caret_rect.h)
            .filter(|h| *h > 2.0)
            .unwrap_or(17.0);
        let width = editor.rect().w;
        if !self.wrap.matches(self.text.len(), width, em.extent, line_h) {
            self.wrap = WrapMap::build(&self.text, width, em.extent, line_h);
        }
        let total = self.text.bytes().filter(|b| *b == b'\n').count() as f32 + 1.0;
        let line = self.wrap.line_at(em.offset, line_h);
        if line.is_finite() {
            line.clamp(0.0, total)
        } else {
            0.0
        }
    }
}

/// 编辑区的「源码行 ↔ 像素」换算表。
///
/// 编辑区是等宽字体，一行折成几个视觉行由窗口宽度和字符数决定，能算：整行的显示宽度
/// （ASCII 记 1、全角记 2、制表符记 4）除以「一行能放多少 ASCII 宽」再向上取整。
/// 「一行放多少」不去猜字号——用内容总高反解：总高是 cpui 自己算的，反解出来的值
/// 自动跟着字体、字号、窗口宽度走，换主题不用改代码。
#[derive(Default)]
struct WrapMap {
    len: usize,
    width: i32,
    extent: i32,
    line_h: i32,
    /// 每行行首的累计视觉行号，长度 = 行数 + 1。
    starts: Vec<f32>,
}

impl WrapMap {
    fn matches(&self, len: usize, width: f32, extent: f32, line_h: f32) -> bool {
        self.len == len
            && self.width == width.round() as i32
            && self.extent == extent.round() as i32
            && self.line_h == line_h.round() as i32
    }

    fn build(text: &str, width: f32, extent: f32, line_h: f32) -> Self {
        // 每行的显示宽度：等宽字体里一个全角字符正好顶两个 ASCII。
        let units: Vec<f32> = text
            .split('\n')
            .map(|line| {
                line.chars()
                    .map(|c| match c {
                        '\t' => 4.0,
                        c if c >= '\u{2E80}' => 2.0,
                        _ => 1.0,
                    })
                    .sum()
            })
            .collect();
        let rows_for = |per_line: f32| -> f32 {
            units
                .iter()
                .map(|units| (units / per_line).ceil().max(1.0))
                .sum()
        };
        // 反解「一行能放多少 ASCII 宽」：让算出来的总高贴住 cpui 给的内容总高。
        let mut lo = 8.0f32;
        let mut hi = 240.0f32;
        for _ in 0..40 {
            let mid = (lo + hi) * 0.5;
            if rows_for(mid) * line_h > extent {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let per_line = ((lo + hi) * 0.5).max(1.0);
        let mut starts = Vec::with_capacity(units.len() + 1);
        let mut acc = 0.0;
        starts.push(0.0);
        for units in &units {
            acc += (units / per_line).ceil().max(1.0);
            starts.push(acc);
        }
        WrapMap {
            len: text.len(),
            width: width.round() as i32,
            extent: extent.round() as i32,
            line_h: line_h.round() as i32,
            starts,
        }
    }

    /// 某个内容偏移对应第几行（0 开始，带行内小数）。
    fn line_at(&self, offset: f32, line_h: f32) -> f32 {
        if self.starts.len() < 2 {
            return 0.0;
        }
        let visual = (offset / line_h.max(1.0)).max(0.0);
        // 二分出「最后一个行首不大于当前视觉行」的那一行。
        let mut lo = 0usize;
        let mut hi = self.starts.len() - 2;
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            if self.starts[mid] <= visual {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let span = (self.starts[lo + 1] - self.starts[lo]).max(0.001);
        lo as f32 + (visual - self.starts[lo]) / span
    }
}

impl MarkdownEditor {
    /// 源码行号 → 预览该滚到的内容高度。
    ///
    /// 块位置存的是窗口坐标，减掉视口顶再加当前偏移就换成内容坐标，滚多少帧都不变。
    fn preview_offset_for(
        &self,
        ui: &mut Ui<'_>,
        preview: &Response,
        pm: &ScrollMetrics,
        line: f32,
    ) -> f32 {
        let Some(view) = ui.scroll_viewport(preview) else {
            return pm.progress() * pm.max_offset();
        };
        let count = self.block_lines.len().min(self.block_tops.len());
        let mut prev: Option<(f32, f32)> = None;
        for i in 0..count {
            // 不可见的块（折叠的 HTML 之类）没有位置，跳过即可。
            let Some(y) = self.block_tops[i] else {
                continue;
            };
            let here = (self.block_lines[i] as f32, y - view.y + pm.offset);
            if here.0 > line {
                return match prev {
                    // 两个相邻块之间按行号线性插值，落到中间某一行也能对上。
                    Some((prev_line, prev_y)) => {
                        let span = (here.0 - prev_line).max(0.001);
                        let t = ((line - prev_line) / span).clamp(0.0, 1.0);
                        prev_y + t * (here.1 - prev_y)
                    }
                    None => here.1,
                };
            }
            prev = Some(here);
        }
        prev.map(|(_, y)| y).unwrap_or(0.0)
    }
}

fn editor_panel(
    ui: &mut Ui<'_>,
    text: &mut String,
    caret: &mut usize,
    height: f32,
) -> Option<Response> {
    let theme = ui.theme();
    // 文本域给死高度：多行文本域会按内容行数长高，撑破外层后状态栏就被顶出窗口。
    let field_height = (height - 16.0).max(40.0);
    let mut out = None;
    ui.container(
        Style::column()
            .w_fill()
            .h(height)
            .overflow_hidden()
            .p(8)
            .bg(theme.background),
    )
    .children(|ui| {
        let response = ui
            .textarea(text)
            .mono()
            .multiline(1)
            .h(field_height)
            .unframed()
            .response();
        if let Some(selection) = ui.text_selection(&response) {
            *caret = selection.caret;
        }
        out = Some(response);
    });
    out
}

fn preview_panel(
    ui: &mut Ui<'_>,
    blocks: &[Block],
    tops: &mut Vec<Option<f32>>,
    images: &mut ImageCache,
    base: Option<&Path>,
    height: f32,
    width: f32,
    lang: Lang,
) -> Option<Response> {
    let theme = ui.theme();
    // 宽度钉成这一栏自己的宽度：只写 `w_fill` 时段落会按整个窗口宽度折行，
    // 窗口变窄后文字就画到窗口外面被裁掉。
    let (_, area) = ui
        .scroll()
        .w(width)
        .h(height)
        .overflow_hidden()
        .bg(theme.background)
        .children_with_response(|ui| {
            ui.container(Style::column().w(width).p(26)).children(|ui| {
                tops.clear();
                preview::render_with_tops(ui, blocks, images, base, lang, tops);
            });
        });
    Some(area)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// 造一个临时目录，测试结束后删除。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("md-drop-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("创建临时目录");
            Self(dir)
        }

        fn write(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, text).expect("写临时文件");
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn dropped_markdown_file_opens() {
        let dir = TempDir::new("file");
        let file = dir.write("notes.md", "# 拖进来的\n\n正文段落。\n");

        let mut editor = MarkdownEditor::new(None, Lang::Zh);
        editor.accept_dropped(vec![file.clone()]);

        assert_eq!(editor.path.as_deref(), Some(file.as_path()));
        assert!(editor.text.contains("正文段落"));
        assert_eq!(editor.folder.as_deref(), Some(dir.0.as_path()));
        assert!(!editor.is_dirty(), "刚打开的文件不应是未保存状态");
    }

    /// 打开过别的文件夹之后，导出与打印的图片基准仍要跟着当前文档，
    /// 否则右栏预览有图、打印预览和导出的 PDF 里一张图都没有。
    #[test]
    fn image_base_follows_document_not_sidebar_folder() {
        let doc = TempDir::new("imgdoc");
        let file = doc.write("notes.md", "![图](pics/a.png)\n");
        let other = TempDir::new("imgother");

        let mut editor = MarkdownEditor::new(None, Lang::Zh);
        editor.accept_dropped(vec![file.clone()]);
        // 模拟「打开文件夹」选了一个不相干的目录
        editor.folder = Some(other.0.clone());

        assert_eq!(
            editor.image_base().as_deref(),
            Some(doc.0.as_path()),
            "图片基准应当跟着文档目录走，而不是侧边栏目录"
        );
    }

    #[test]
    fn dropped_folder_fills_sidebar() {
        let dir = TempDir::new("folder");
        dir.write("a.md", "# A\n");
        dir.write("b.markdown", "# B\n");
        dir.write("c.txt", "not markdown\n");

        let mut editor = MarkdownEditor::new(None, Lang::Zh);
        editor.accept_dropped(vec![dir.0.clone()]);

        assert_eq!(editor.folder.as_deref(), Some(dir.0.as_path()));
        assert_eq!(editor.files.len(), 3, "md / markdown / txt 都应进入列表");
        assert!(editor.path.is_none(), "只拖文件夹不应打开文档");
    }

    #[test]
    fn dropped_several_files_opens_first_markdown() {
        let dir = TempDir::new("many");
        let first = dir.write("first.md", "# 第一个\n");
        let second = dir.write("second.md", "# 第二个\n");

        let mut editor = MarkdownEditor::new(None, Lang::Zh);
        editor.accept_dropped(vec![first.clone(), second]);

        assert_eq!(editor.path.as_deref(), Some(first.as_path()));
        let status = editor.status.clone().unwrap_or_default();
        assert!(
            status.contains("另有 1 个 Markdown 文件未打开"),
            "状态栏要提示忽略的文件：{status}"
        );
    }

    #[test]
    fn dropped_non_markdown_is_refused() {
        let dir = TempDir::new("pdf");
        let pdf = dir.0.join("report.pdf");
        fs::write(
            &pdf,
            b"%PDF-1.7\n1 0 obj\n<<>>\nstream\n\x00\x01\x02\nendstream\n",
        )
        .expect("写 pdf");

        let mut editor = MarkdownEditor::new(None, Lang::Zh);
        let before = editor.text.clone();
        editor.accept_dropped(vec![pdf]);

        assert!(editor.path.is_none(), "非 Markdown 文件不应被打开");
        assert_eq!(editor.text, before, "正文不应被二进制内容污染");
        let status = editor.status.clone().unwrap_or_default();
        assert!(
            status.contains("report.pdf"),
            "状态栏要指出是哪个文件：{status}"
        );
        assert!(
            status.contains("不是 Markdown"),
            "状态栏要说明原因：{status}"
        );
        assert!(status.contains("没有打开"), "要明确说明没有打开：{status}");
    }

    #[test]
    fn dropped_pdf_beside_markdown_is_ignored() {
        let dir = TempDir::new("mixed");
        let md = dir.write("a.md", "# A\n");
        let pdf = dir.0.join("b.pdf");
        fs::write(&pdf, b"%PDF-1.7\n\x00\n").expect("写 pdf");

        let mut editor = MarkdownEditor::new(None, Lang::Zh);
        editor.accept_dropped(vec![pdf, md.clone()]);

        assert_eq!(editor.path.as_deref(), Some(md.as_path()));
        let status = editor.status.clone().unwrap_or_default();
        assert!(
            status.contains("忽略了 1 个非 Markdown 文件"),
            "状态栏要提示被忽略的文件：{status}"
        );
    }

    #[test]
    fn dropped_file_respects_unsaved_changes() {
        let dir = TempDir::new("dirty");
        let file = dir.write("other.md", "# 别的文件\n");

        let mut editor = MarkdownEditor::new(None, Lang::Zh);
        editor.text.push_str("未保存的改动");
        editor.accept_dropped(vec![file]);

        assert!(editor.path.is_none(), "有未保存改动时不应切换文件");
        let status = editor.status.clone().unwrap_or_default();
        assert!(status.contains("未保存"), "状态栏应提示先保存：{status}");
    }

    #[test]
    fn dropping_nothing_useful_reports_status() {
        let mut editor = MarkdownEditor::new(None, Lang::Zh);
        editor.accept_dropped(Vec::new());
        let status = editor.status.clone().unwrap_or_default();
        assert!(
            status.contains(".md"),
            "状态栏应提示需要 Markdown 文件：{status}"
        );
    }

    /// 从 PDF 里捞出所有位图的宽度：图片没加载上时 Chromium 只会放一个
    /// 14×16 的破损图标，光看 `/Subtype /Image` 个数会把「丢图」当成「有图」。
    fn image_widths(pdf: &[u8]) -> Vec<u32> {
        let text = String::from_utf8_lossy(pdf);
        text.split("/Width ")
            .skip(1)
            .filter_map(|rest| {
                rest.trim_start()
                    .split(['/', ' ', '\r', '\n'])
                    .next()
                    .and_then(|digits| digits.parse::<u32>().ok())
            })
            .collect()
    }

    /// 端到端：侧边栏指向别的文件夹时，导出 PDF 仍要带上文档里的相对路径图片。
    /// 会真的拉起一次无头浏览器，默认忽略：
    /// `cargo test export_pdf_keeps_document_images -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn export_pdf_keeps_document_images() {
        let doc = TempDir::new("pdf-images");
        let pics = doc.0.join("pics");
        fs::create_dir_all(&pics).expect("建图片目录");
        fs::copy(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/screenshots/print-preview.png"),
            // 中文文件名，顺带守住「链接先被 URL 编码、导出端要解回来」这条路
            pics.join("入场流程画布.png"),
        )
        .expect("复制图片");
        let file = doc.write("doc.md", "# 图文\n\n![预览](pics/入场流程画布.png)\n");
        let other = TempDir::new("pdf-other");

        let mut editor = MarkdownEditor::new(None, Lang::Zh);
        editor.accept_dropped(vec![file]);
        // 用户此前打开过另一个文件夹，侧边栏目录与文档目录已经分离
        editor.folder = Some(other.0.clone());

        let target = std::env::temp_dir().join(format!("md-pdf-img-{}.pdf", std::process::id()));
        let _ = fs::remove_file(&target);
        crate::export::export_pdf(
            &editor.text,
            "doc",
            editor.image_base().as_deref(),
            &target,
            Lang::Zh,
        )
        .expect("导出 PDF");

        let bytes = fs::read(&target).expect("读回 PDF");
        let widths = image_widths(&bytes);
        println!("IMAGE-OK> size={} widths={:?}", bytes.len(), widths);
        let _ = fs::remove_file(&target);

        assert!(
            widths.iter().any(|width| *width > 200),
            "PDF 里要出现真图，不能只剩破损占位图标（位图宽度 {widths:?}，共 {} 字节）",
            bytes.len()
        );
    }
}
