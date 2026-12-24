//! Markdown 预览 / 编辑器：Rust + CPUI（CPU 渲染的即时模式 UI）。

mod app;
mod document;
mod markdown;
mod preview;

use std::path::PathBuf;

use cpui::{Color, Options, Theme};

fn main() {
    let initial = std::env::args().nth(1).map(PathBuf::from);

    let accent = Color::hex(0x4f8cff);
    let options = Options {
        title: "Markdown 编辑器".to_string(),
        size: (1360.0, 880.0),
        min_size: Some((860.0, 520.0)),
        centered: true,
        themes: (
            Theme::light().with_accent(accent),
            Theme::dark().with_accent(accent),
        ),
        ..Options::default()
    };

    if let Err(err) = cpui::run(options, app::MarkdownEditor::new(initial)) {
        eprintln!("启动失败：{err}");
    }
}
