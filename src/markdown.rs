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
    /// 图片的地址：有值时 `text` 是它的替代文字。
    pub image: Option<String>,
    /// 行内公式的 LaTeX 原文：有值时 `text` 也是它，便于降级成正文字。
    pub math: Option<String>,
    /// 该公式是 `$$...$$` 块级写法：段落里只有它时提成 `Block::Math`。
    pub math_block: bool,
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
    /// 独占一段的图片：`alt` 是替代文字，`src` 是原始地址。
    Image {
        src: String,
        alt: String,
    },
    /// 独立成行的公式：`tex` 是 `$$...$$` 里的原文。
    Math {
        tex: String,
    },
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
            image: None,
            math: None,
            math_block: false,
        }
    }
}

enum Frame {
    /// 根：`blocks` 是成品块，`lines` 是每个顶层块的起始行号（0 开始），
    /// `pending` 是正在解析的那个顶层块的行号。编辑区和预览区靠它对齐滚动位置。
    Root {
        blocks: Vec<Block>,
        lines: Vec<usize>,
        pending: usize,
    },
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

/// 解析整篇 Markdown。程序里走 [`parse_indexed`]（还要行号表），这个只给测试用。
#[cfg(test)]
pub fn parse(source: &str) -> Vec<Block> {
    parse_indexed(source).0
}

/// 解析整篇 Markdown，同时给出每个顶层块的起始行号（0 开始）。
///
/// 两个区滚动对齐要用它：只知道"滚了百分之几"对不上位置（源码一行在预览里可能是一张
/// 几百像素高的图），得知道"这一屏顶部是第几行"以及"那一行在预览里落在哪个块的哪一段"。
pub fn parse_indexed(source: &str) -> (Vec<Block>, Vec<usize>) {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_MATH);

    // 每行起始字节偏移，事件里的 range.start 落在第几行二分一下就有。
    let mut line_starts = vec![0usize];
    line_starts.extend(
        source
            .bytes()
            .enumerate()
            .filter(|(_, b)| *b == b'\n')
            .map(|(i, _)| i + 1),
    );

    let mut frames: Vec<Frame> = vec![Frame::Root {
        blocks: Vec::new(),
        lines: Vec::new(),
        pending: 0,
    }];
    let mut style = Style::default();
    // 正在解析的图片：`![alt](src)` 里的 alt 走 Text 事件，src 在起始标签上。
    let mut image_src: Option<String> = None;
    let mut image_alt = String::new();

    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                // 顶层块的起点：记下它从第几行开始。嵌套块（引用 / 列表项里的块）跟着
                // 外层块走，不改这个值。
                if frames.len() == 1
                    && matches!(
                        tag,
                        Tag::Paragraph
                            | Tag::Heading { .. }
                            | Tag::BlockQuote(_)
                            | Tag::CodeBlock(_)
                            | Tag::List(_)
                            | Tag::Table(_)
                    )
                {
                    if let Some(Frame::Root { pending, .. }) = frames.first_mut() {
                        *pending = line_of(&line_starts, range.start);
                    }
                }
                match tag {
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
                    Tag::Image { dest_url, .. } => {
                        style.link += 1;
                        image_src = Some(dest_url.to_string());
                        image_alt.clear();
                    }
                    _ => {}
                }
            }
            Event::End(tag) => match tag {
                TagEnd::Paragraph => {
                    if let Some(Frame::Para(spans)) = pop(&mut frames) {
                        push_block(&mut frames, to_block(spans));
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
                            blocks.insert(0, to_block(spans));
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
                    if let Some(Frame::Table {
                        head, rows, row, ..
                    }) = pop(&mut frames)
                    {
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
                TagEnd::Image => {
                    style.link = style.link.saturating_sub(1);
                    if let Some(src) = image_src.take() {
                        let mut span = style.span(std::mem::take(&mut image_alt));
                        span.image = Some(src);
                        // 空替代文字的图片也不能被丢掉，所以不走 append。
                        push_image_span(&mut frames, span);
                    }
                }
                _ => {}
            },
            Event::Text(text) => {
                if image_src.is_some() {
                    image_alt.push_str(&text);
                } else {
                    append(&mut frames, style.span(text.to_string()));
                }
            }
            Event::Code(text) => {
                let mut span = style.span(text.to_string());
                span.code = true;
                append(&mut frames, span);
            }
            Event::SoftBreak => append(&mut frames, style.span(" ".to_string())),
            Event::HardBreak => append(&mut frames, style.span("\n".to_string())),
            Event::InlineMath(tex) => {
                let mut span = style.span(tex.to_string());
                span.math = Some(tex.to_string());
                // 空公式也要留个位置，所以不走 append。
                push_image_span(&mut frames, span);
            }
            Event::DisplayMath(tex) => {
                // pulldown-cmark 把 $$...$$ 也发在段落内部，先记成 span，
                // 等段落收尾时若整段只有它就提成块级公式。
                let mut span = style.span(String::new());
                span.text = tex.to_string();
                span.math = Some(tex.to_string());
                span.math_block = true;
                push_image_span(&mut frames, span);
            }
            Event::Rule => {
                if frames.len() == 1 {
                    if let Some(Frame::Root { pending, .. }) = frames.first_mut() {
                        *pending = line_of(&line_starts, range.start);
                    }
                }
                push_block(&mut frames, Block::Rule);
            }
            Event::TaskListMarker(checked) => {
                if let Some(Frame::Item { checked: slot, .. }) = frames.last_mut() {
                    *slot = Some(checked);
                }
            }
            _ => {}
        }
    }

    match frames.swap_remove(0) {
        Frame::Root { blocks, lines, .. } => (blocks, lines),
        _ => (Vec::new(), Vec::new()),
    }
}

/// 某个字节偏移在第几行（0 开始）。
fn line_of(line_starts: &[usize], offset: usize) -> usize {
    match line_starts.binary_search(&offset) {
        Ok(index) => index,
        Err(index) => index.saturating_sub(1),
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
        Some(Frame::Root {
            blocks,
            lines,
            pending,
        }) => {
            blocks.push(block);
            lines.push(*pending);
        }
        Some(Frame::Quote(blocks)) => blocks.push(block),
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
        Some(Frame::Table {
            cell: Some(cell), ..
        }) => push_span(cell, span),
        Some(Frame::Code { code, .. }) => code.push_str(&span.text),
        _ => {}
    }
}

fn push_image_span(frames: &mut Vec<Frame>, span: Span) {
    match frames.last_mut() {
        Some(Frame::Para(spans)) => push_span(spans, span),
        Some(Frame::Heading(_, spans)) => push_span(spans, span),
        Some(Frame::Item { spans, .. }) => push_span(spans, span),
        Some(Frame::Table {
            cell: Some(cell), ..
        }) => push_span(cell, span),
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
            && last.image == span.image
            && last.math == span.math
            && last.math_block == span.math_block
        {
            last.text.push_str(&span.text);
            return;
        }
    }
    spans.push(span);
}

/// 一张图独占一段时提成块级图片，否则仍按段落（行内图片只显示替代文字）。
fn to_block(spans: Vec<Span>) -> Block {
    let spans = trim_spans(spans);
    // 整段只有一个 $$...$$ 时当块级公式，居中单独排版。
    if spans.len() == 1 && spans[0].math_block {
        if let Some(tex) = spans[0].math.clone() {
            return Block::Math { tex };
        }
    }
    if let Some(index) = spans.iter().position(|s| s.image.is_some()) {
        let only_image = spans
            .iter()
            .enumerate()
            .all(|(i, s)| i == index || s.text.trim().is_empty());
        if only_image {
            let span = &spans[index];
            return Block::Image {
                src: span.image.clone().unwrap_or_default(),
                alt: span.text.clone(),
            };
        }
    }
    Block::Paragraph(spans)
}

fn trim_spans(mut spans: Vec<Span>) -> Vec<Span> {
    if let Some(first) = spans.first_mut() {
        first.text = first.text.trim_start().to_string();
    }
    if let Some(last) = spans.last_mut() {
        last.text = last.text.trim_end().to_string();
    }
    spans.retain(|s| !s.text.is_empty() || s.image.is_some() || s.math.is_some());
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
    fn parses_standalone_image_as_block() {
        let blocks = parse("![应用图标](pics/icon.png)\n");
        match blocks.first() {
            Some(Block::Image { src, alt }) => {
                assert_eq!(src, "pics/icon.png");
                assert_eq!(alt, "应用图标");
            }
            other => panic!("期望图片块，得到 {:?}", other.map(std::mem::discriminant)),
        }
    }

    #[test]
    fn keeps_inline_image_inside_paragraph() {
        let blocks = parse("图见 ![截图](a.png) 下面\n");
        match blocks.first() {
            Some(Block::Paragraph(spans)) => {
                assert!(spans.iter().any(|s| s.image.as_deref() == Some("a.png")));
                assert!(text_of(spans).contains("下面"), "正文文字要保留");
            }
            other => panic!("期望段落，得到 {:?}", other.map(std::mem::discriminant)),
        }
    }

    #[test]
    fn image_block_survives_trim() {
        // 没有替代文字、前后带空白的图片，也要成为图片块而不是被裁掉。
        let blocks = parse("\n  ![](b.png)  \n");
        assert!(
            matches!(blocks.first(), Some(Block::Image { src, .. }) if src == "b.png"),
            "空 alt 的图片不能丢"
        );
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
        assert!(
            items[0]
                .blocks
                .iter()
                .any(|b| matches!(b, Block::List { .. }))
        );
    }

    #[test]
    fn display_math_becomes_block() {
        let blocks = parse("$$\\frac{a}{b}$$\n");
        assert!(
            matches!(blocks.first(), Some(Block::Math { .. })),
            "块级公式没解析出来，块数={}",
            blocks.len()
        );
    }

    #[test]
    fn inline_math_becomes_span() {
        let blocks = parse("设 $x^2$ 为变量\n");
        match blocks.first() {
            Some(Block::Paragraph(spans)) => {
                assert!(spans.iter().any(|s| s.math.is_some()), "行内公式没解析出来");
            }
            Some(_) => panic!("期望段落，实际不是段落"),
            None => panic!("没有解析出任何块"),
        }
    }

    #[test]
    fn indexed_lines_point_at_block_starts() {
        let source = "# 标题\n\n第一段\n\n- 项目甲\n- 项目乙\n\n```rust\nfn main() {}\n```\n";
        let (blocks, lines) = parse_indexed(source);
        assert_eq!(blocks.len(), lines.len(), "行号表要和块一一对应");
        assert_eq!(blocks.len(), 4, "标题 / 段落 / 列表 / 代码块");

        let line_of = |needle: &str| {
            let at = source.find(needle).expect("样本里没有这段文字");
            source[..at].matches('\n').count()
        };
        assert_eq!(lines[0], line_of("# 标题"));
        assert_eq!(lines[1], line_of("第一段"));
        assert_eq!(lines[2], line_of("- 项目甲"));
        assert_eq!(lines[3], line_of("```rust"));
    }

    #[test]
    fn indexed_lines_skip_nested_blocks_of_quotes() {
        // 引用里的块不开新的顶层块，行号表只有一条，不能跟着往里跳。
        let (blocks, lines) = parse_indexed("> 引用第一段\n>\n> 引用第二段\n");
        assert_eq!(blocks.len(), 1);
        assert_eq!(lines, vec![0]);
    }
}
