//! Markdown 解析：把源文本转成一棵与 UI 无关的块树，供预览面板渲染。

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// 行内片段
#[derive(Clone, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: bool,
}

impl Span {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Default::default()
        }
    }
}

#[derive(Clone)]
pub struct ListItem {
    pub marker: String,
    pub checked: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Clone)]
pub enum Block {
    Heading {
        level: u8,
        spans: Vec<Span>,
    },
    Paragraph(Vec<Span>),
    Code {
        lang: String,
        code: String,
    },
    Quote(Vec<Block>),
    List {
        items: Vec<ListItem>,
    },
    Rule,
    Table {
        head: Vec<Vec<Span>>,
        rows: Vec<Vec<Vec<Span>>>,
    },
}

impl Block {
    /// 预览里只有空白的段落不值得占位。
    pub fn is_visible(&self) -> bool {
        match self {
            Block::Paragraph(spans) => spans.iter().any(|s| !s.text.trim().is_empty()),
            _ => true,
        }
    }
}

/// 行内样式栈
#[derive(Default)]
struct Style {
    bold: u32,
    italic: u32,
    strike: u32,
    link: u32,
}

impl Style {
    fn span(&self, text: String) -> Span {
        Span {
            text,
            bold: self.bold > 0,
            italic: self.italic > 0,
            strike: self.strike > 0,
            link: self.link > 0,
            code: false,
        }
    }
}

enum Frame {
    Root(Vec<Block>),
    Quote(Vec<Block>),
    Item {
        marker: String,
        checked: Option<bool>,
        spans: Vec<Span>,
        blocks: Vec<Block>,
    },
    Para(Vec<Span>),
    Heading(u8, Vec<Span>),
    Code {
        lang: String,
        code: String,
    },
    List {
        ordered: bool,
        next: u64,
        items: Vec<ListItem>,
    },
    Table {
        head: Vec<Vec<Span>>,
        rows: Vec<Vec<Vec<Span>>>,
        row: Vec<Vec<Span>>,
        cell: Option<Vec<Span>>,
    },
}

fn heading_level(level: HeadingLevel) -> u8 {
    level as u8
}

/// 解析整篇 Markdown。
pub fn parse(source: &str) -> Vec<Block> {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);

    let mut frames: Vec<Frame> = vec![Frame::Root(Vec::new())];
    let mut style = Style::default();

    for event in Parser::new_ext(source, options) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => frames.push(Frame::Para(Vec::new())),
                Tag::Heading { level, .. } => {
                    frames.push(Frame::Heading(heading_level(level), Vec::new()))
                }
                Tag::BlockQuote(_) => frames.push(Frame::Quote(Vec::new())),
                Tag::CodeBlock(kind) => {
                    let lang = match kind {
                        CodeBlockKind::Fenced(info) => {
                            info.split_whitespace().next().unwrap_or("").to_owned()
                        }
                        CodeBlockKind::Indented => String::new(),
                    };
                    frames.push(Frame::Code {
                        lang,
                        code: String::new(),
                    });
                }
                Tag::List(start) => frames.push(Frame::List {
                    ordered: start.is_some(),
                    next: start.unwrap_or(1),
                    items: Vec::new(),
                }),
                Tag::Item => {
                    let (ordered, number) = match frames.last_mut() {
                        Some(Frame::List { ordered, next, .. }) => {
                            let n = *next;
                            *next += 1;
                            (*ordered, n)
                        }
                        _ => (false, 0),
                    };
                    let marker = if ordered {
                        format!("{number}.")
                    } else {
                        "•".to_string()
                    };
                    frames.push(Frame::Item {
                        marker,
                        checked: None,
                        spans: Vec::new(),
                        blocks: Vec::new(),
                    });
                }
                Tag::Table(_) => frames.push(Frame::Table {
                    head: Vec::new(),
                    rows: Vec::new(),
                    row: Vec::new(),
                    cell: None,
                }),
                Tag::TableCell => {
                    if let Some(Frame::Table { cell, .. }) = frames.last_mut() {
                        *cell = Some(Vec::new());
                    }
                }
                Tag::Emphasis => style.italic += 1,
                Tag::Strong => style.bold += 1,
                Tag::Strikethrough => style.strike += 1,
                Tag::Link { .. } => style.link += 1,
                Tag::Image { .. } => {
                    style.link += 1;
                    append(&mut frames, style.span("🖼 ".to_string()));
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => {
                    if let Some(Frame::Para(spans)) = pop(&mut frames) {
                        push_block(&mut frames, Block::Paragraph(trim_spans(spans)));
                    }
                }
                TagEnd::Heading(_) => {
                    if let Some(Frame::Heading(level, spans)) = pop(&mut frames) {
                        push_block(
                            &mut frames,
                            Block::Heading {
                                level,
                                spans: trim_spans(spans),
                            },
                        );
                    }
                }
                TagEnd::BlockQuote(_) => {
                    if let Some(Frame::Quote(blocks)) = pop(&mut frames) {
                        push_block(&mut frames, Block::Quote(blocks));
                    }
                }
                TagEnd::CodeBlock => {
                    if let Some(Frame::Code { lang, code }) = pop(&mut frames) {
                        let code = code.trim_end_matches('\n').to_string();
                        push_block(&mut frames, Block::Code { lang, code });
                    }
                }
                TagEnd::List(_) => {
                    if let Some(Frame::List { items, .. }) = pop(&mut frames) {
                        push_block(&mut frames, Block::List { items });
                    }
                }
                TagEnd::Item => {
                    if let Some(Frame::Item {
                        marker,
                        checked,
                        spans,
                        blocks,
                    }) = pop(&mut frames)
                    {
                        let mut blocks = blocks;
                        let spans = trim_spans(spans);
                        if !spans.is_empty() {
                            blocks.insert(0, Block::Paragraph(spans));
                        }
                        if let Some(Frame::List { items, .. }) = frames.last_mut() {
                            items.push(ListItem {
                                marker,
                                checked,
                                blocks,
                            });
                        }
                    }
                }
                TagEnd::TableHead => {
                    if let Some(Frame::Table { head, row, .. }) = frames.last_mut() {
                        *head = std::mem::take(row);
                    }
                }
                TagEnd::TableRow => {
                    if let Some(Frame::Table { rows, row, .. }) = frames.last_mut() {
                        rows.push(std::mem::take(row));
                    }
                }
                TagEnd::TableCell => {
                    if let Some(Frame::Table { row, cell, .. }) = frames.last_mut() {
                        let spans = cell.take().map(trim_spans).unwrap_or_default();
                        row.push(spans);
                    }
                }
                TagEnd::Table => {
                    if let Some(Frame::Table { head, rows, row, .. }) = pop(&mut frames) {
                        let mut rows = rows;
                        if !row.is_empty() {
                            rows.push(row);
                        }
                        push_block(&mut frames, Block::Table { head, rows });
                    }
                }
                TagEnd::Emphasis => style.italic = style.italic.saturating_sub(1),
                TagEnd::Strong => style.bold = style.bold.saturating_sub(1),
                TagEnd::Strikethrough => style.strike = style.strike.saturating_sub(1),
                TagEnd::Link => style.link = style.link.saturating_sub(1),
                TagEnd::Image => style.link = style.link.saturating_sub(1),
                _ => {}
            },
            Event::Text(text) => append(&mut frames, style.span(text.to_string())),
            Event::Code(text) => {
                let mut span = style.span(text.to_string());
                span.code = true;
                append(&mut frames, span);
            }
            Event::SoftBreak => append(&mut frames, style.span(" ".to_string())),
            Event::HardBreak => append(&mut frames, style.span("\n".to_string())),
            Event::Rule => push_block(&mut frames, Block::Rule),
            Event::TaskListMarker(checked) => {
                if let Some(Frame::Item { checked: slot, .. }) = frames.last_mut() {
                    *slot = Some(checked);
                }
            }
            _ => {}
        }
    }

    match frames.swap_remove(0) {
        Frame::Root(blocks) => blocks,
        _ => Vec::new(),
    }
}

fn pop(frames: &mut Vec<Frame>) -> Option<Frame> {
    if frames.len() > 1 { frames.pop() } else { None }
}

fn push_block(frames: &mut Vec<Frame>, block: Block) {
    if let Some(Frame::Table { .. }) = frames.last() {
        return;
    }
    // 紧凑列表项里，块级内容之前的行内文字要先变成段落。
    if let Some(Frame::Item { spans, blocks, .. }) = frames.last_mut() {
        if !spans.is_empty() {
            let spans = trim_spans(std::mem::take(spans));
            if !spans.is_empty() {
                blocks.push(Block::Paragraph(spans));
            }
        }
        blocks.push(block);
        return;
    }
    match frames.last_mut() {
        Some(Frame::Root(blocks)) | Some(Frame::Quote(blocks)) => blocks.push(block),
        _ => {}
    }
}

fn append(frames: &mut Vec<Frame>, span: Span) {
    if span.text.is_empty() {
        return;
    }
    match frames.last_mut() {
        Some(Frame::Para(spans)) => push_span(spans, span),
        Some(Frame::Heading(_, spans)) => push_span(spans, span),
        Some(Frame::Item { spans, .. }) => push_span(spans, span),
        Some(Frame::Table { cell: Some(cell), .. }) => push_span(cell, span),
        Some(Frame::Code { code, .. }) => code.push_str(&span.text),
        _ => {}
    }
}

fn push_span(spans: &mut Vec<Span>, span: Span) {
    if let Some(last) = spans.last_mut() {
        if last.bold == span.bold
            && last.italic == span.italic
            && last.code == span.code
            && last.strike == span.strike
            && last.link == span.link
        {
            last.text.push_str(&span.text);
            return;
        }
    }
    spans.push(span);
}

fn trim_spans(mut spans: Vec<Span>) -> Vec<Span> {
    if let Some(first) = spans.first_mut() {
        first.text = first.text.trim_start().to_string();
    }
    if let Some(last) = spans.last_mut() {
        last.text = last.text.trim_end().to_string();
    }
    spans.retain(|s| !s.text.is_empty());
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(spans: &[Span]) -> String {
        spans.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn parses_headings_and_paragraphs() {
        let blocks = parse("# 标题\n\n一段 **粗** 与 `代码`。\n");
        assert_eq!(blocks.len(), 2);
        match &blocks[0] {
            Block::Heading { level, spans } => {
                assert_eq!(*level, 1);
                assert_eq!(text_of(spans), "标题");
            }
            other => panic!("期望标题，得到 {:?}", std::mem::discriminant(other)),
        }
        match &blocks[1] {
            Block::Paragraph(spans) => {
                assert!(spans.iter().any(|s| s.bold && s.text == "粗"));
                assert!(spans.iter().any(|s| s.code && s.text == "代码"));
            }
            _ => panic!("期望段落"),
        }
    }

    #[test]
    fn parses_table() {
        let blocks = parse("| 语法 | 支持 |\n| --- | --- |\n| 表格 | 是 |\n");
        let table = blocks
            .iter()
            .find_map(|b| match b {
                Block::Table { head, rows } => Some((head, rows)),
                _ => None,
            })
            .expect("应当解析出表格");
        let (head, rows) = table;
        assert_eq!(head.len(), 2, "表头两列");
        assert_eq!(text_of(&head[0]), "语法");
        assert_eq!(rows.len(), 1, "一行数据");
        assert_eq!(text_of(&rows[0][1]), "是");
    }

    #[test]
    fn parses_task_list_and_quote() {
        let blocks = parse("> 引用里的一段\n\n- [x] 完成\n- [ ] 未完成\n");
        let quote = blocks
            .iter()
            .find_map(|b| match b {
                Block::Quote(inner) => Some(inner),
                _ => None,
            })
            .expect("应当解析出引用");
        assert!(matches!(quote.first(), Some(Block::Paragraph(_))));

        let items = blocks
            .iter()
            .find_map(|b| match b {
                Block::List { items } => Some(items),
                _ => None,
            })
            .expect("应当解析出列表");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].checked, Some(true));
        assert_eq!(items[1].checked, Some(false));
    }

    #[test]
    fn parses_code_block_and_rule() {
        let blocks = parse("```rust\nfn main() {}\n```\n\n---\n");
        match &blocks[0] {
            Block::Code { lang, code } => {
                assert_eq!(lang, "rust");
                assert_eq!(code, "fn main() {}");
            }
            _ => panic!("期望代码块"),
        }
        assert!(blocks.iter().any(|b| matches!(b, Block::Rule)));
    }

    #[test]
    fn nested_list_stays_inside_item() {
        let blocks = parse("- 外层\n  - 内层\n");
        let items = blocks
            .iter()
            .find_map(|b| match b {
                Block::List { items } => Some(items),
                _ => None,
            })
            .expect("应当解析出列表");
        assert_eq!(items.len(), 1);
        assert!(items[0].blocks.iter().any(|b| matches!(b, Block::List { .. })));
    }
}
