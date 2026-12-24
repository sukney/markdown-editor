//! 预览面板：把解析出来的块树渲染成 CPUI 控件。

use cpui::{FontWeight, Style, TableColumn, Ui};

use crate::markdown::{Block, Span};

/// 把行内片段拼成纯文本（表头标题用）。
fn plain_text(spans: &[Span]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

/// 渲染一组块。
pub fn render(ui: &mut Ui<'_>, blocks: &[Block]) {
    for block in blocks {
        if !block.is_visible() {
            continue;
        }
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
                ui.container(Style::column().w_fill().my(4))
                    .children(|ui| {
                        paragraph(ui, spans);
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
                            render(ui, blocks);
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
                                        render(ui, &item.blocks);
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
