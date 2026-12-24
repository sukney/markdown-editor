//! 应用主体：顶栏、侧栏、编辑区、预览区、状态栏。

use std::path::PathBuf;
use std::sync::LazyLock;

use cpui::{App, FileDialog, FileDialogOutcome, Shortcut, Style, Ui};

use crate::document;
use crate::markdown::{self, Block};
use crate::preview;

const DIALOG_OPEN: &str = "dialog-open";
const DIALOG_FOLDER: &str = "dialog-folder";
const DIALOG_SAVE: &str = "dialog-save";

static K_OPEN: LazyLock<Shortcut> = LazyLock::new(|| Shortcut::parse("mod-o").unwrap());
static K_SAVE: LazyLock<Shortcut> = LazyLock::new(|| Shortcut::parse("mod-s").unwrap());
static K_SAVE_AS: LazyLock<Shortcut> = LazyLock::new(|| Shortcut::parse("mod-shift-s").unwrap());
static K_SIDEBAR: LazyLock<Shortcut> = LazyLock::new(|| Shortcut::parse("mod-b").unwrap());
static K_PREVIEW: LazyLock<Shortcut> = LazyLock::new(|| Shortcut::parse("mod-e").unwrap());

/// 界面上产生、在帧末统一执行的操作。
enum Action {
    Open,
    OpenFolder,
    Save,
    SaveAs,
    LoadFile(PathBuf),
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
}

const WELCOME: &str = r#"# 欢迎使用 Markdown 编辑器

这是一个用 **Rust + CPUI** 写成的 Markdown 预览 / 编辑器：界面完全由 CPU 绘制，不需要显卡。

## 可以做什么

- 左侧是文件列表，点开 `打开` 或按 `Ctrl+O` 选择任意 `.md` 文件
- 中间是**源码编辑区**，右侧是**实时预览**，拖动中间的竖线可以调整比例
- `Ctrl+S` 保存，`Ctrl+Shift+S` 另存为，`Ctrl+E` 收起预览，`Ctrl+B` 收起侧栏

## Markdown 支持情况

| 语法 | 是否支持 |
| --- | --- |
| 标题、段落、强调 | 支持 |
| 有序 / 无序列表 | 支持 |
| 任务列表 | 支持 |
| 引用 | 支持 |
| 代码块 | 支持 |
| 表格 | 支持 |

> 提示：把这段示例改掉，或者打开你自己的笔记试试。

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
        };
        if let Some(path) = initial {
            app.load(path);
        }
        app
    }

    fn is_dirty(&self) -> bool {
        self.text != self.saved_text
    }

    fn display_name(&self) -> String {
        match &self.path {
            Some(path) => document::file_name(path),
            None => "未命名.md".to_string(),
        }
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
    }

    fn hotkeys(&self, ui: &Ui<'_>, action: &mut Option<Action>) {
        if ui.shortcut_pressed(*K_OPEN) {
            *action = Some(Action::Open);
        } else if ui.shortcut_pressed(*K_SAVE_AS) {
            *action = Some(Action::SaveAs);
        } else if ui.shortcut_pressed(*K_SAVE) {
            *action = Some(Action::Save);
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
            Some(Action::LoadFile(path)) => self.load(path),
            Some(Action::ToggleSidebar) => self.show_sidebar = !self.show_sidebar,
            Some(Action::TogglePreview) => self.show_preview = !self.show_preview,
        }
    }

    fn header(&mut self, ui: &mut Ui<'_>, action: &mut Option<Action>) {
        let theme = ui.theme();
        let name = self.display_name();
        let dirty = self.is_dirty();
        let sidebar = self.show_sidebar;
        let preview = self.show_preview;
        ui.container(
            Style::row()
                .w_fill()
                .px(12)
                .py(8)
                .gap(8)
                .items_center(),
        )
        .children(|ui| {
            ui.text(name).font_medium().truncate();
            if dirty {
                ui.text("●").text_sm().text_color(theme.warning);
            }
            ui.spacer();
            if ui.button("打开").small().clicked() {
                *action = Some(Action::Open);
            }
            if ui.button("保存").small().primary().clicked() {
                *action = Some(Action::Save);
            }
            if ui.button("另存为").small().clicked() {
                *action = Some(Action::SaveAs);
            }
            ui.vertical_separator();
            if ui
                .button(if sidebar { "隐藏侧栏" } else { "文件列表" })
                .small()
                .clicked()
            {
                *action = Some(Action::ToggleSidebar);
            }
            if ui
                .button(if preview { "只看编辑" } else { "显示预览" })
                .small()
                .clicked()
            {
                *action = Some(Action::TogglePreview);
            }
        });
    }

    fn body(&mut self, ui: &mut Ui<'_>, action: &mut Option<Action>) {
        ui.container(Style::row().fill()).children(|ui| {
            if self.show_sidebar {
                self.sidebar(ui, action);
                ui.vertical_separator();
            }
            if self.show_preview {
                let Self {
                    text,
                    blocks,
                    split,
                    caret,
                    ..
                } = self;
                ui.resizable(split)
                    .min(320.0)
                    .first(|ui| editor_panel(ui, text, caret))
                    .second(|ui| preview_panel(ui, blocks));
            } else {
                editor_panel(ui, &mut self.text, &mut self.caret);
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
                ui.text(folder_name).text_sm().muted().truncate();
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
                    let text = ui.text(name).text_sm();
                    if active {
                        text.text_color(theme.accent);
                    } else {
                        text;
                    }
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
                .px(12)
                .py(6)
                .gap(14)
                .items_center(),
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
            ui.spacer();
            ui.text(location).text_sm().muted().truncate();
        });
    }
}

impl App for MarkdownEditor {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if self.parsed_for != self.text {
            self.reparse();
        }

        self.poll_dialogs(ui);

        let mut action: Option<Action> = None;
        self.hotkeys(ui, &mut action);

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
        ui.container(Style::column().fill().bg(theme.background))
            .children(|ui| {
                self.header(ui, &mut action);
                ui.separator();
                self.body(ui, &mut action);
                ui.separator();
                self.status_bar(ui);
            });

        self.apply(action, ui);
    }
}

fn editor_panel(ui: &mut Ui<'_>, text: &mut String, caret: &mut usize) {
    let theme = ui.theme();
    ui.container(Style::column().fill().p(8).bg(theme.background))
        .children(|ui| {
            let response = ui
                .textarea(text)
                .mono()
                .multiline(1)
                .h_fill()
                .unframed()
                .response();
            if let Some(selection) = ui.text_selection(&response) {
                *caret = selection.caret;
            }
        });
}

fn preview_panel(ui: &mut Ui<'_>, blocks: &[Block]) {
    let theme = ui.theme();
    ui.scroll().fill().bg(theme.background).children(|ui| {        ui.container(Style::column().w_fill().p(26)).children(|ui| {
            preview::render(ui, blocks);
        });
    });
}
