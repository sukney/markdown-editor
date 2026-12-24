//! Markdown 预览 / 编辑器：Rust + CPUI（CPU 渲染的即时模式 UI）。

mod app;
mod document;
mod export;
mod images;
mod markdown;
mod math;
mod preview;
mod win;

use std::path::PathBuf;

use cpui::{Bitmap, Color, Options, Theme};

fn main() {
    let initial = std::env::args().nth(1).map(PathBuf::from);

    let accent = Color::hex(0x4f8cff);
    let options = Options {
        title: "Markdown 编辑器".to_string(),
        // 这里的 size 是「还原后」的窗口尺寸；启动即最大化，铺满屏幕。
        size: (1360.0, 880.0),
        min_size: Some((860.0, 520.0)),
        maximized: true,
        centered: true,
        // 不要系统标题栏：窗口顶部那条由界面自己画（标题、按钮、拖动都在 header 里），
        // 少了系统标题栏这一条，画布就和窗口一样大，最大化 / 还原都不会错位。
        // 顶部延伸到标题栏只对 macOS 有意义，Windows 上 insets 为 0。
        decorations: false,
        integrated_title_bar: true,
        icon: window_icon(),
        app_id: Some("markdown-editor".to_string()),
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

/// 标题栏与任务栏图标，编译期就嵌进可执行文件，运行时不需要外部文件。
fn window_icon() -> Option<Bitmap> {
    const PNG: &[u8] = include_bytes!("../assets/icon-256.png");
    match Bitmap::from_png(PNG) {
        Ok(bitmap) => Some(bitmap),
        Err(err) => {
            eprintln!("图标读取失败：{err}");
            None
        }
    }
}
