#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Markdown 预览 / 编辑器：Rust + CPUI（CPU 渲染的即时模式 UI）。
//!
//! release 构建走 `windows_subsystem = "windows"`：双击 exe 不会再弹一个黑底命令窗口。
//! debug 构建保留控制台，`cargo run` 时还能直接看到 panic 和 eprintln。

mod app;
mod document;
mod export;
mod i18n;
mod images;
mod markdown;
mod math;
mod pdfview;
mod preview;
mod print;
mod win;

use std::path::PathBuf;

use cpui::{Bitmap, Color, MotionEffect, Options, Theme};

use crate::i18n::Lang;

/// 去掉滚轮的缓动。
///
/// cpui 默认把鼠标滚轮的每一格做一次 0.12s 的 glide 动画；连续滚快时目标位置
/// 不停被改写，画面只能一直追目标，手感就是「轮子转完了、内容还在后面爬」。
/// 编辑器和预览都需要滚动即时跟手，所以把 Scroll 这一项动效关掉，其它动效保留。
fn scrolled_theme(theme: Theme) -> Theme {
    theme.with_motion_effect(MotionEffect::Scroll, false)
}

fn main() {
    let initial = std::env::args().nth(1).map(PathBuf::from);
    let lang = i18n::load_lang();

    let accent = Color::hex(0x4f8cff);
    let options = Options {
        title: match lang {
            Lang::Zh => "Markdown 编辑器",
            Lang::En => "Markdown Editor",
        }
        .to_string(),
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
            scrolled_theme(Theme::light().with_accent(accent)),
            scrolled_theme(Theme::dark().with_accent(accent)),
        ),
        ..Options::default()
    };

    if let Err(err) = cpui::run(options, app::MarkdownEditor::new(initial, lang)) {
        report_fatal(&format!("启动失败 / failed to start：{err}"));
    }
}

/// 启动失败时把原因留下来。
///
/// release 构建是 GUI 子系统，没有控制台，`eprintln!` 写出去的东西系统直接丢掉，
/// 用户只会看到「双击了但什么都没起来」。所以改成写日志文件 + 弹系统错误框。
fn report_fatal(message: &str) {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let log = std::path::PathBuf::from(local)
            .join("markdown-editor")
            .join("error.log");
        if let Some(parent) = log.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&log, format!("{message}\n"));
    }
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        let text = HSTRING::from(message);
        let caption = HSTRING::from("Markdown 编辑器 / Markdown Editor");
        // 没有窗口可挂，hwnd 传 None，错误框独立弹出。
        let _ = unsafe { MessageBoxW(None, &text, &caption, MB_OK | MB_ICONERROR) };
    }
    #[cfg(not(windows))]
    eprintln!("{message}");
}

/// 标题栏与任务栏图标，编译期就嵌进可执行文件，运行时不需要外部文件。
fn window_icon() -> Option<Bitmap> {
    const PNG: &[u8] = include_bytes!("../assets/icon-256.png");
    match Bitmap::from_png(PNG) {
        Ok(bitmap) => Some(bitmap),
        Err(err) => {
            eprintln!("图标读取失败 / icon failed to load：{err}");
            None
        }
    }
}
