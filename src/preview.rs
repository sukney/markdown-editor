//! 预览面板：把解析出来的块树渲染成 CPUI 控件。

use std::path::Path;

use cpui::{FontWeight, IconName, Style, TableColumn, Ui};

use crate::i18n::{self, Lang};
use crate::images::ImageCache;
use crate::markdown::{Block, Span};

/// 把行内片段拼成纯文本（表头标题用）。
fn plain_text(spans: &[Span]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

/// 渲染一组块。
pub fn render(
    ui: &mut Ui<'_>,
    blocks: &[Block],
    images: &mut ImageCache,
    base: Option<&Path>,
    lang: Lang,
) {
    render_with_tops(ui, blocks, images, base, lang, &mut Vec::new());
}

/// 渲染一组块，同时把每个顶层块在这次布局里的窗口 y 记进 `tops`。
///
/// 不可见的块记 `None`，下标和 `blocks` 严格一一对应——两个区滚动的对齐要靠这张表
/// 把"源码第几行"换算成"预览里哪个位置"。递归渲染（引用、列表项）时调用 `render`，
/// 只记最外层，右栏的滚动本来就是按顶层块走的。
pub fn render_with_tops(
    ui: &mut Ui<'_>,
    blocks: &[Block],
    images: &mut ImageCache,
    base: Option<&Path>,
    lang: Lang,
    tops: &mut Vec<Option<f32>>,
) {
    for block in blocks {
        if !block.is_visible() {
            tops.push(None);
            continue;
        }
        let (_, area) = ui
            .container(Style::column().w_fill())
            .children_with_response(|ui| {
                render_block(ui, block, images, base, lang);
            });
        tops.push(Some(area.rect().y));
    }
}

/// 单个块的排版。
fn render_block(
    ui: &mut Ui<'_>,
    block: &Block,
    images: &mut ImageCache,
    base: Option<&Path>,
    lang: Lang,
) {
    match block {
        Block::Heading { level, spans } => {
            let size = match level {
                1 => 30.0,
                2 => 24.0,
                3 => 20.0,
                4 => 18.0,
                _ => 16.0,
            };
            let top = if *level <= 2 { 22 } else { 16 };
            ui.container(Style::column().w_fill().mt(top).mb(2))
                .children(|ui| {
                    paragraph_styled(ui, spans, Some(size), Some(FontWeight::SEMIBOLD));
                });
        }
        Block::Paragraph(spans) => {
            ui.container(Style::column().w_fill().my(4)).children(|ui| {
                paragraph(ui, spans);
            });
        }
        Block::Image { src, alt } => {
            image_block(ui, src, alt, images, base, lang);
        }
        Block::Math { tex } => {
            let theme = ui.theme();
            let nodes = crate::math::parse(tex);
            let size = 17.0;
            let dim = crate::math::measure(&nodes, size, true);
            // 上下留一点余量：分式、积分上下限、上标容易顶到画布边缘被裁掉。
            let pad = 4.0;
            let height = (dim.h() + pad).max(size * 1.4);
            // 画布自己定尺寸，公式在里面按坐标排版，不会被弹性布局压扁。
            ui.container(Style::row().w_fill().my(10).justify_center())
                .children(|ui| {
                    ui.canvas(dim.w, height).paint(|p| {
                        crate::math::paint(
                            p,
                            &nodes,
                            size,
                            theme.foreground,
                            dim.up + 2.0,
                            true,
                            dim.w,
                        );
                    });
                });
        }
        Block::Code { lang, code } => {
            let theme = ui.theme();
            ui.container(
                Style::column()
                    .w_fill()
                    .my(10)
                    .p(14)
                    .gap(6)
                    .bg(theme.muted)
                    .rounded(8),
            )
            .children(|ui| {
                if !lang.is_empty() {
                    ui.text(lang.to_lowercase()).text_sm().muted();
                }
                ui.text(code).mono().text_sm();
            });
        }
        Block::Quote(blocks) => {
            let theme = ui.theme();
            ui.container(Style::row().w_fill().my(8).pl(14))
                .text_color(theme.muted_foreground)
                .children(|ui| {
                    ui.container(Style::column().w_fill()).children(|ui| {
                        render(ui, blocks, images, base, lang);
                    });
                });
        }
        Block::List { items } => {
            let theme = ui.theme();
            ui.container(Style::column().w_fill().my(6).gap(4))
                .children(|ui| {
                    for item in items {
                        ui.container(Style::row().w_fill().gap(8)).children(|ui| {
                            let marker = match item.checked {
                                Some(true) => "☑".to_string(),
                                Some(false) => "☐".to_string(),
                                None => item.marker.clone(),
                            };
                            let tint = match item.checked {
                                Some(true) => theme.success,
                                _ => theme.muted_foreground,
                            };
                            ui.text(marker).mono().text_color(tint).w(30);
                            ui.container(Style::column().w_fill().gap(2))
                                .children(|ui| {
                                    render(ui, &item.blocks, images, base, lang);
                                });
                        });
                    }
                });
        }
        Block::Rule => {
            ui.container(Style::column().w_fill().my(10))
                .children(|ui| {
                    ui.separator();
                });
        }
        Block::Table { head, rows } => {
            let widest = rows.iter().map(|r| r.len()).max().unwrap_or(0);
            let columns_count = head.len().max(widest).max(1);
            let titles: Vec<String> = (0..columns_count)
                .map(|i| head.get(i).map(|cell| plain_text(cell)).unwrap_or_default())
                .collect();
            let columns: Vec<TableColumn> = titles
                .iter()
                .map(|title| TableColumn::new(title.as_str()))
                .collect();
            let _ = ui
                .container(Style::column().w_fill().my(10))
                .children(|ui| {
                    ui.table(&columns, rows.len()).show(|row, i| {
                        for column in 0..columns_count {
                            let cell: &[Span] = rows
                                .get(i)
                                .and_then(|cells| cells.get(column))
                                .map(|spans| spans.as_slice())
                                .unwrap_or(&[]);
                            row.cell(|ui| {
                                paragraph(ui, cell);
                            });
                        }
                    })
                });
        }
    }
}

/// 一张独占一段的图片：按预览可用宽度等比缩放，取不到就画占位提示。
fn image_block(
    ui: &mut Ui<'_>,
    src: &str,
    alt: &str,
    images: &mut ImageCache,
    base: Option<&Path>,
    lang: Lang,
) {
    let theme = ui.theme();
    let room = (ui.available_width() - 4.0).max(120.0);
    let loaded = images.get(src, base);
    let label = if alt.trim().is_empty() { src } else { alt };
    ui.container(Style::column().w_fill().my(8))
        .children(|ui| match loaded {
            Some(bitmap) => {
                let (pw, ph) = bitmap.size();
                let (pw, ph) = (pw.max(1) as f32, ph.max(1) as f32);
                // 只缩小不放大，另外压一个高度上限，免得超长图把整页挤没。
                let scale = (room / pw).min(540.0 / ph).min(1.0).max(0.01);
                ui.image(bitmap)
                    .size((pw * scale).max(1.0), (ph * scale).max(1.0))
                    .alt(label);
            }
            None => {
                ui.container(
                    Style::row()
                        .w_fill()
                        .p(16)
                        .gap(10)
                        .items_center()
                        .rounded(8)
                        .border(1.0, theme.border)
                        .bg(theme.muted),
                )
                .children(|ui| {
                    ui.icon(IconName::Image).text_color(theme.muted_foreground);
                    ui.container(Style::column().w_fill().gap(2))
                        .children(|ui| {
                            ui.text(label).text_sm();
                            ui.text(i18n::tf(
                                lang,
                                || format!("图片无法显示：{src}"),
                                || format!("Image not available: {src}"),
                            ))
                            .text_sm()
                            .muted();
                        });
                });
            }
        });
}

/// 一段带行内样式的文字。
fn paragraph(ui: &mut Ui<'_>, spans: &[Span]) {
    paragraph_styled(ui, spans, None, None);
}

/// 一段带行内样式的文字，可统一指定字号与字重（标题、表头用）。
fn paragraph_styled(
    ui: &mut Ui<'_>,
    spans: &[Span],
    size: Option<f32>,
    weight: Option<FontWeight>,
) {
    let theme = ui.theme();
    // 段落里有行内公式时，文字和公式要并排摆：整段拆成若干段文字 + 若干段公式。
    if spans.iter().any(|span| span.math.is_some()) {
        let base = size.unwrap_or(15.0);
        ui.container(
            Style::row()
                .w_fill()
                .items_center()
                .gap(1.0)
                .overflow_hidden(),
        )
        .children(|ui| {
            let mut run: Vec<&Span> = Vec::new();
            for span in spans {
                match &span.math {
                    Some(tex) => {
                        if !run.is_empty() {
                            rich_text_run(ui, &run, size, weight);
                            run.clear();
                        }
                        let nodes = crate::math::parse(tex);
                        let dim = crate::math::measure(&nodes, base, false);
                        // 行内公式也用画布：高度对齐一行文字，基线放在文字中线上。
                        // 多给 3px 高度，避免上标顶部被画布边缘切开。
                        let height = (dim.h() + 3.0).max(base * 1.3);
                        ui.canvas(dim.w + 2.0, height).paint(|p| {
                            let baseline = height / 2.0 + base * 0.30;
                            crate::math::paint(
                                p,
                                &nodes,
                                base,
                                theme.foreground,
                                baseline,
                                false,
                                dim.w + 2.0,
                            );
                        });
                    }
                    None => run.push(span),
                }
            }
            if !run.is_empty() {
                rich_text_run(ui, &run, size, weight);
            }
        });
        return;
    }
    let refs: Vec<&Span> = spans.iter().collect();
    rich_text_run(ui, &refs, size, weight);
}

/// 用富文本控件排一段纯文字。
fn rich_text_run(ui: &mut Ui<'_>, spans: &[&Span], size: Option<f32>, weight: Option<FontWeight>) {
    let theme = ui.theme();
    let text = ui.rich_text::<()>(|t| {
        for span in spans {
            if span.text.is_empty() {
                continue;
            }
            if span.code {
                t.code(span.text.clone());
                continue;
            }
            let mut run = t.text(span.text.clone());
            if span.link {
                run = run.text_color(theme.accent).underline();
            }
            if span.bold || weight.is_some() {
                run = run.font_bold();
            }
            if span.italic {
                run = run.italic();
            }
            if span.strike {
                run = run.line_through();
            }
        }
    });
    if let Some(size) = size {
        let _ = text.text_size(size);
    }
}
