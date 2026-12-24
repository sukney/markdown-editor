//! 应用主体：顶栏、侧栏、编辑区、预览区、状态栏。

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::mpsc::{Receiver, TryRecvError};

use cpui::{App, FileDialog, FileDialogOutcome, IconName, Shortcut, Style, Ui};

use crate::document;
use crate::export;
use crate::images::ImageCache;
use crate::markdown::{self, Block};
use crate::preview;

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
static K_PDF: LazyLock<Shortcut> = LazyLock::new(|| Shortcut::parse("mod-p").unwrap());

/// 界面上产生、在帧末统一执行的操作。
enum Action {
    Open,
    OpenFolder,
    Save,
    SaveAs,
    ExportPdf,
    LoadFile(PathBuf),
    /// 从系统拖进来的路径，可能是文件，也可能是文件夹。
    Drop(Vec<PathBuf>),
    ToggleSidebar,
    TogglePreview,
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
    blocks: Vec<Block>,
    /// 已解析文本的副本，用来判断是否需要重新解析。
    parsed_for: String,
    words: usize,
    caret: usize,
    status: Option<String>,
    title: String,
    pending_open: bool,
    pending_folder: bool,
    pending_save: bool,
    pending_pdf: bool,
    /// 正在后台打印 PDF 时，结果从这里回来。
    export_rx: Option<Receiver<Result<PathBuf, String>>>,
    /// 上一帧的窗口客户区尺寸，用来发现「窗口被拉伸 / 最大化 / 还原」。
    last_client: (f32, f32),
    /// 预览里用到的图片，按路径缓存已解码的位图。
    images: ImageCache,
}

const WELCOME: &str = r#"# 欢迎使用 Markdown 编辑器

这是一个用 **Rust + CPUI** 写成的 Markdown 预览 / 编辑器：界面完全由 CPU 绘制，不需要显卡。

## 可以做什么

- 左侧是文件列表，点开 `打开` 或按 `Ctrl+O` 选择任意 `.md` 文件
- 中间是**源码编辑区**，右侧是**实时预览**，拖动中间的竖线可以调整比例
- `Ctrl+S` 保存，`Ctrl+Shift+S` 另存为，`Ctrl+E` 收起预览，`Ctrl+B` 收起侧栏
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

impl MarkdownEditor {
    pub fn new(initial: Option<PathBuf>) -> Self {
        let mut app = Self {
            path: None,
            text: WELCOME.to_string(),
            saved_text: WELCOME.to_string(),
            folder: None,
            files: Vec::new(),
            show_sidebar: true,
            show_preview: true,
            split: 560.0,
            blocks: Vec::new(),
            parsed_for: String::new(),
            words: 0,
            caret: 0,
            status: None,
            title: String::new(),
            pending_open: false,
            pending_folder: false,
            pending_save: false,
            pending_pdf: false,
            export_rx: None,
            last_client: (0.0, 0.0),
            images: ImageCache::default(),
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
    }

    fn display_name(&self) -> String {
        let name = match &self.path {
            Some(path) => document::file_name(path),
            None => "未命名.md".to_string(),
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
        self.blocks = markdown::parse(&self.text);
        self.words = document::word_count(&self.text);
        self.parsed_for = self.text.clone();
    }

    fn load(&mut self, path: PathBuf) {
        if self.is_dirty() {
            self.status = Some("当前文档有未保存的修改，请先保存（Ctrl+S）".into());
            return;
        }
        match document::read_file(&path) {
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
                self.status = Some(format!("已打开 {}", document::file_name(&path)));
            }
            Err(err) => self.status = Some(format!("打开失败：{err}")),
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
        match document::write_file(&path, &self.text) {
            Ok(()) => {
                self.saved_text = self.text.clone();
                self.folder = path.parent().map(|p| p.to_path_buf());
                if let Some(dir) = &self.folder {
                    self.files = document::scan_folder(dir);
                }
                self.status = Some(format!("已保存 {}", document::file_name(&path)));
                self.path = Some(path);
            }
            Err(err) => self.status = Some(format!("保存失败：{err}")),
        }
    }

    fn poll_dialogs(&mut self, ui: &mut Ui<'_>) {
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
                        self.status = Some("系统文件对话框不可用".into())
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
                        self.status = Some(format!("{} 个 Markdown 文件", self.files.len()));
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
                        self.status = Some("系统文件对话框不可用".into())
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
                        self.status = Some("系统文件对话框不可用".into())
                    }
                    FileDialogOutcome::Cancelled => {}
                    _ => {}
                }
            }
        }
    }

    /// 打印 PDF 交给后台线程，界面不会因此卡住。
    fn start_export(&mut self, target: PathBuf) {
        if self.export_rx.is_some() {
            return;
        }
        let source = self.text.clone();
        let title = self
            .path
            .as_ref()
            .map(|path| {
                path.file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_else(|| self.display_name())
            })
            .unwrap_or_else(|| "未命名".to_string());
        let base_dir = self.folder.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.export_rx = Some(rx);
        self.set_status(format!("正在导出 {}…", document::file_name(&target)));
        std::thread::spawn(move || {
            let result = export::export_pdf(&source, &title, base_dir.as_deref(), &target)
                .map(|()| target);
            let _ = tx.send(result);
        });
    }

    fn export(&mut self, ui: &mut Ui<'_>) {
        if self.export_rx.is_some() {
            self.set_status("正在导出 PDF，请稍候…");
            return;
        }
        let target = match &self.path {
            Some(path) => export::suggested_path(path),
            None => {
                let mut dialog = FileDialog::save_file()
                    .file_name("未命名.pdf")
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

    /// 后台导出结束就把结果显示到状态栏。
    fn poll_export(&mut self, ui: &mut Ui<'_>) {
        let Some(rx) = &self.export_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(path)) => {
                self.export_rx = None;
                self.set_status(format!("已导出 {}", document::file_name(&path)));
            }
            Ok(Err(message)) => {
                self.export_rx = None;
                self.set_status(message);
            }
            Err(TryRecvError::Empty) => {
                ui.request_repaint_after(std::time::Duration::from_millis(120));
            }
            Err(TryRecvError::Disconnected) => {
                self.export_rx = None;
                self.set_status("导出中断");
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
            Some(Action::LoadFile(path)) => self.load(path),
            Some(Action::Drop(paths)) => self.accept_dropped(paths),
            Some(Action::ToggleSidebar) => self.show_sidebar = !self.show_sidebar,
            Some(Action::TogglePreview) => self.show_preview = !self.show_preview,
        }
    }

    /// 处理从系统拖进来的路径：文件夹设为文件列表根，Markdown 文件直接打开。
    fn accept_dropped(&mut self, paths: Vec<PathBuf>) {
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
            self.status = Some(format!("{} 个 Markdown 文件", self.files.len()));
            self.folder = Some(dir);
        }

        if files.is_empty() {
            if self.folder.is_some() {
                return;
            }
            self.status = Some("拖入 .md 文件或文件夹才能打开".into());
            return;
        }

        // 多个文件时只打开第一个 Markdown 文件，其余的忽略。
        let markdown: Vec<PathBuf> = files
            .iter()
            .filter(|path| document::is_markdown(path))
            .cloned()
            .collect();
        let candidate = markdown.first().cloned().or_else(|| files.first().cloned());
        let Some(path) = candidate else { return };
        let ignored = files.len().saturating_sub(1);

        self.load(path);
        if ignored > 0 {
            let extra = format!("（本次拖入 {ignored} 个文件，只打开了第一个）");
            self.status = Some(match self.status.take() {
                Some(text) => format!("{text}{extra}"),
                None => extra,
            });
        }
    }

    /// 文件被拖到窗口上方时，把正文区换成整块的拖放提示。
    fn drop_hint(&self, ui: &mut Ui<'_>, height: f32) {
        let theme = ui.theme();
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
                ui.icon(IconName::FileMarkdown)
                    .text_color(theme.accent);
                ui.text("松开鼠标即可打开").font_medium();
                ui.text("支持 .md / .markdown 文件，也支持拖入文件夹")
                    .text_sm()
                    .muted();
            });
        });
    }

    fn header(&mut self, ui: &mut Ui<'_>, action: &mut Option<Action>, width: f32) {
        let theme = ui.theme();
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
                    .button("打开")
                    .small()
                    .icon(IconName::FolderOpen)
                    .clicked()
                {
                    *action = Some(Action::Open);
                }
                if ui
                    .button("保存")
                    .small()
                    .primary()
                    .icon(IconName::Save)
                    .clicked()
                {
                    *action = Some(Action::Save);
                }
                if ui
                    .button("另存为")
                    .small()
                    .icon_only()
                    .icon(IconName::Download)
                    .tooltip("另存为（Ctrl+Shift+S）")
                    .clicked()
                {
                    *action = Some(Action::SaveAs);
                }
                let exporting = self.export_rx.is_some();
                if ui
                    .button(if exporting { "导出中" } else { "PDF" })
                    .small()
                    .icon(IconName::Printer)
                    .disabled(exporting)
                    .tooltip("导出 PDF（Ctrl+P）")
                    .clicked()
                {
                    *action = Some(Action::ExportPdf);
                }
                ui.vertical_separator();
                if ui
                    .button("侧栏")
                    .small()
                    .icon_only()
                    .icon(if sidebar {
                        IconName::SidebarCollapsed
                    } else {
                        IconName::Sidebar
                    })
                    .tooltip(if sidebar {
                        "隐藏文件列表（Ctrl+B）"
                    } else {
                        "显示文件列表（Ctrl+B）"
                    })
                    .clicked()
                {
                    *action = Some(Action::ToggleSidebar);
                }
                if ui
                    .button("预览")
                    .small()
                    .icon_only()
                    .icon(if preview { IconName::EyeOff } else { IconName::Eye })
                    .tooltip(if preview {
                        "只看编辑（Ctrl+E）"
                    } else {
                        "显示预览（Ctrl+E）"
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
                .button("最小化")
                .small()
                .icon_only()
                .icon(IconName::Minus)
                .tooltip("最小化")
                .clicked()
            {
                ui.minimize_window();
            }
            if ui
                .button(if maximized { "还原" } else { "最大化" })
                .small()
                .icon_only()
                .icon(if maximized {
                    IconName::WindowRestore
                } else {
                    IconName::WindowMaximize
                })
                .tooltip(if maximized { "还原" } else { "最大化" })
                .clicked()
            {
                ui.set_window_maximized(!maximized);
            }
            if ui
                .button("关闭")
                .small()
                .icon_only()
                .icon(IconName::Close)
                .tooltip("关闭")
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
                {
                    let Self {
                        text,
                        blocks,
                        caret,
                        images,
                        path,
                        ..
                    } = self;
                    // 图片相对地址按当前文档所在目录解析。
                    let base = path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
                    ui.resizable(&mut split)
                        .min(240.0)
                        .min_rest(220.0)
                        .first(|ui| editor_panel(ui, text, caret, height))
                        .second(|ui| {
                            preview_panel(ui, blocks, images, base.as_deref(), height, preview_width)
                        });
                }
                self.split = split;
            } else {
                // 太窄就只留编辑区，把宽度全给文字，避免预览被裁掉一半。
                editor_panel(ui, &mut self.text, &mut self.caret, height);
            }
        });
    }

    fn sidebar(&mut self, ui: &mut Ui<'_>, action: &mut Option<Action>) {
        let theme = ui.theme();
        let folder_name = match &self.folder {
            Some(dir) => document::file_name(dir),
            None => "未选择文件夹".to_string(),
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
                if ui.button("选择").small().ghost().clicked() {
                    *action = Some(Action::OpenFolder);
                }
            });
            if !has_files {
                ui.container(Style::column().w_fill().px(12).py(6)).children(|ui| {
                    ui.text("这个文件夹里还没有 Markdown 文件")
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

    fn status_bar(&self, ui: &mut Ui<'_>) {
        let theme = ui.theme();
        let (line, column) = document::line_col(&self.text, self.caret);
        let location = match &self.path {
            Some(path) => path.display().to_string(),
            None => "未保存的新文档".to_string(),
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
            ui.text(format!("行 {} 列 {}", line + 1, column + 1))
                .text_sm()
                .muted();
            ui.text(format!("共 {lines} 行")).text_sm().muted();
            ui.text(format!("{words} 字")).text_sm().muted();
            if let Some(status) = status {
                ui.text(status).text_sm().text_color(theme.accent);
            }
            ui.text(location).text_sm().muted().truncate();
            if std::env::var("MD_SIZE_LOG").is_ok() {
                // 量尺：逻辑 100x20，用来在截图里定位状态栏与绘制缩放。
                ui.container(
                    Style::row()
                        .w(100.0)
                        .h(20.0)
                        .bg(cpui::Color::hex(0xff00ff)),
                );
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

        let mut action: Option<Action> = None;
        self.hotkeys(ui, &mut action);

        // 从系统拖入文件夹或文件。
        if action.is_none() {
            let dropped = ui.dropped_files();
            if !dropped.is_empty() {
                action = Some(Action::Drop(dropped.to_vec()));
            }
        }

        let title = format!(
            "{}{} — Markdown 编辑器",
            self.display_name(),
            if self.is_dirty() { " *" } else { "" }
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

        self.apply(action, ui);
    }
}

fn editor_panel(ui: &mut Ui<'_>, text: &mut String, caret: &mut usize, height: f32) {
    let theme = ui.theme();
    // 文本域给死高度：多行文本域会按内容行数长高，撑破外层后状态栏就被顶出窗口。
    let field_height = (height - 16.0).max(40.0);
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
    });
}

fn preview_panel(
    ui: &mut Ui<'_>,
    blocks: &[Block],
    images: &mut ImageCache,
    base: Option<&Path>,
    height: f32,
    width: f32,
) {
    let theme = ui.theme();
    // 宽度钉成这一栏自己的宽度：只写 `w_fill` 时段落会按整个窗口宽度折行，
    // 窗口变窄后文字就画到窗口外面被裁掉。
    ui.scroll()
        .w(width)
        .h(height)
        .overflow_hidden()
        .bg(theme.background)
        .children(|ui| {
            ui.container(Style::column().w(width).p(26)).children(|ui| {
                preview::render(ui, blocks, images, base);
            });
        });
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

        let mut editor = MarkdownEditor::new(None);
        editor.accept_dropped(vec![file.clone()]);

        assert_eq!(editor.path.as_deref(), Some(file.as_path()));
        assert!(editor.text.contains("正文段落"));
        assert_eq!(editor.folder.as_deref(), Some(dir.0.as_path()));
        assert!(!editor.is_dirty(), "刚打开的文件不应是未保存状态");
    }

    #[test]
    fn dropped_folder_fills_sidebar() {
        let dir = TempDir::new("folder");
        dir.write("a.md", "# A\n");
        dir.write("b.markdown", "# B\n");
        dir.write("c.txt", "not markdown\n");

        let mut editor = MarkdownEditor::new(None);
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

        let mut editor = MarkdownEditor::new(None);
        editor.accept_dropped(vec![first.clone(), second]);

        assert_eq!(editor.path.as_deref(), Some(first.as_path()));
        let status = editor.status.clone().unwrap_or_default();
        assert!(status.contains("只打开了第一个"), "状态栏要提示忽略的文件：{status}");
    }

    #[test]
    fn dropped_file_respects_unsaved_changes() {
        let dir = TempDir::new("dirty");
        let file = dir.write("other.md", "# 别的文件\n");

        let mut editor = MarkdownEditor::new(None);
        editor.text.push_str("未保存的改动");
        editor.accept_dropped(vec![file]);

        assert!(editor.path.is_none(), "有未保存改动时不应切换文件");
        let status = editor.status.clone().unwrap_or_default();
        assert!(status.contains("未保存"), "状态栏应提示先保存：{status}");
    }

    #[test]
    fn dropping_nothing_useful_reports_status() {
        let mut editor = MarkdownEditor::new(None);
        editor.accept_dropped(Vec::new());
        let status = editor.status.clone().unwrap_or_default();
        assert!(status.contains(".md"), "状态栏应提示需要 Markdown 文件：{status}");
    }
}
