//! 公式排版：把 LaTeX 的一个实用子集和化学式解析成排版节点，再用 CPUI 的容器拼出来。
//!
//! 这里不是完整的 TeX：只覆盖写笔记、写作业、写文档时真正会用到的那些写法——
//! 上下标、分式、根号、求和 / 积分、希腊字母、常用关系与运算符号，外加 `\ce{}` 化学式。
//! 排版靠「行容器 + 基线对齐 + 绘制偏移」，不追求 TeX 的间距精度。

use cpui::{Color, Font, FontKind, Painter};

/// 上下标相对主字号的比例。
const SCRIPT_SCALE: f32 = 0.70;
/// 分式的分子分母比例。
const FRAC_SCALE: f32 = 0.95;
/// 上标相对基线抬起多少倍字号。
const SUP_SHIFT: f32 = 0.42;
/// 下标相对基线下压多少倍字号。
const SUB_SHIFT: f32 = 0.16;

/// 排版节点。
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// 并排的一行。
    Row(Vec<Node>),
    /// 原样文字（一个字符或多个）。
    Text(String),
    /// 固定宽度的空白。
    Space(f32),
    /// 带上标 / 下标的主体。
    Script {
        base: Box<Node>,
        sup: Option<Box<Node>>,
        sub: Option<Box<Node>>,
    },
    /// 分式。
    Frac { num: Box<Node>, den: Box<Node> },
    /// 根号。
    Sqrt {
        index: Option<Box<Node>>,
        body: Box<Node>,
    },
    /// 大型运算符（求和、积分等），显示模式下上下限在正上下方。
    Big {
        symbol: String,
        sup: Option<Box<Node>>,
        sub: Option<Box<Node>>,
    },
    /// 字母上方的修饰（`\vec` 箭头、`\bar` 横线、`\hat` 帽子等），画在字的上方。
    Accent { mark: String, body: Box<Node> },
}

/// 命令到字符的映射：希腊字母、运算符、箭头、关系符和常见修饰。
fn symbol(command: &str) -> Option<&'static str> {
    let found = match command {
        // 希腊字母
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" => "ε",
        "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "vartheta" => "ϑ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "varpi" => "ϖ",
        "rho" => "ρ",
        "sigma" => "σ",
        "varsigma" => "ς",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" => "φ",
        "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        // 运算
        "pm" => "±",
        "mp" => "∓",
        "times" => "×",
        "div" => "÷",
        "cdot" => "·",
        "ast" => "∗",
        "star" => "⋆",
        "circ" => "∘",
        "bullet" => "•",
        "oplus" => "⊕",
        "otimes" => "⊗",
        "odot" => "⊙",
        // 关系
        "le" => "≤",
        "leq" => "≤",
        "ge" => "≥",
        "geq" => "≥",
        "ne" => "≠",
        "neq" => "≠",
        "approx" => "≈",
        "equiv" => "≡",
        "sim" => "∼",
        "simeq" => "≃",
        "cong" => "≅",
        "propto" => "∝",
        "ll" => "≪",
        "gg" => "≫",
        "perp" => "⊥",
        "parallel" => "∥",
        // 集合与逻辑
        "in" => "∈",
        "notin" => "∉",
        "ni" => "∋",
        "subset" => "⊂",
        "supset" => "⊃",
        "subseteq" => "⊆",
        "supseteq" => "⊇",
        "cup" => "∪",
        "cap" => "∩",
        "emptyset" => "∅",
        "varnothing" => "∅",
        "forall" => "∀",
        "exists" => "∃",
        "nexists" => "∄",
        "neg" => "¬",
        "land" => "∧",
        "lor" => "∨",
        "wedge" => "∧",
        "vee" => "∨",
        "implies" => "⟹",
        "iff" => "⟺",
        // 箭头
        "to" => "→",
        "rightarrow" => "→",
        "leftarrow" => "←",
        "gets" => "←",
        "leftrightarrow" => "↔",
        "Rightarrow" => "⇒",
        "Leftarrow" => "⇐",
        "Leftrightarrow" => "⇔",
        "mapsto" => "↦",
        "uparrow" => "↑",
        "downarrow" => "↓",
        "longrightarrow" => "⟶",
        "Longrightarrow" => "⟹",
        // 大型运算符
        "sum" => "∑",
        "prod" => "∏",
        "coprod" => "∐",
        "int" => "∫",
        "iint" => "∬",
        "iiint" => "∭",
        "oint" => "∮",
        "bigcup" => "⋃",
        "bigcap" => "⋂",
        // 杂项
        "infty" => "∞",
        "partial" => "∂",
        "nabla" => "∇",
        "hbar" => "ℏ",
        "ell" => "ℓ",
        "Re" => "ℜ",
        "Im" => "ℑ",
        "aleph" => "ℵ",
        "angle" => "∠",
        "degree" => "°",
        "prime" => "′",
        "therefore" => "∴",
        "because" => "∵",
        "ldots" => "…",
        "cdots" => "⋯",
        "vdots" => "⋮",
        "ddots" => "⋱",
        "dagger" => "†",
        "ddagger" => "‡",
        "surd" => "√",
        "checkmark" => "✓",
        "triangle" => "△",
        "square" => "□",
        // 括号与定界符
        "langle" => "⟨",
        "rangle" => "⟩",
        "lfloor" => "⌊",
        "rfloor" => "⌋",
        "lceil" => "⌈",
        "rceil" => "⌉",
        "lbrace" => "{",
        "rbrace" => "}",
        "vert" => "|",
        "Vert" => "‖",
        "backslash" => "\\",
        "mid" => "|",
        "nmid" => "∤",
        "lvert" => "|",
        "rvert" => "|",
        "lVert" => "‖",
        "rVert" => "‖",
        // 其它常见符号
        "AA" => "Å",
        "angstrom" => "Å",
        "asymp" => "≍",
        "doteq" => "≐",
        "prec" => "≺",
        "succ" => "≻",
        "nleq" => "≰",
        "ngeq" => "≱",
        "subsetneq" => "⊊",
        "triangleq" => "≜",
        "diamond" => "⋄",
        "bigcirc" => "◯",
        "wp" => "℘",
        "flat" => "♭",
        "sharp" => "♯",
        "natural" => "♮",
        "clubsuit" => "♣",
        "heartsuit" => "♡",
        "spadesuit" => "♠",
        "diamondsuit" => "♢",
        "Box" => "□",
        "blacksquare" => "■",
        // 化学里常见的箭头写法
        "ce" => "",
        _ => return None,
    };
    Some(found)
}

/// 空白命令对应的宽度，单位是当前字号的倍数。
fn space(command: &str) -> Option<f32> {
    Some(match command {
        "," => 0.17,
        ":" => 0.22,
        ";" => 0.28,
        "!" => 0.0,
        " " => 0.3,
        "quad" => 1.0,
        "qquad" => 2.0,
        "enspace" => 0.5,
        _ => return None,
    })
}

/// 上下标 / 分式这类命令要吃掉的参数个数。
fn takes_arguments(command: &str) -> usize {
    match command {
        "frac" | "dfrac" | "tfrac" => 2,
        "sqrt" => 1,
        "text" | "mathrm" | "mathbf" | "mathit" | "operatorname" => 1,
        "vec" | "bar" | "hat" | "dot" | "ddot" | "overline" | "underline" | "tilde" => 1,
        "ce" => 1,
        "boxed" => 1,
        _ => 0,
    }
}

/// 解析停在哪个收尾符上。
#[derive(Clone, Copy, PartialEq)]
enum Stop {
    Eof,
    Brace,
    Bracket,
}

impl Stop {
    fn hit(self, c: char) -> bool {
        match self {
            Stop::Eof => false,
            Stop::Brace => c == '}',
            Stop::Bracket => c == ']',
        }
    }
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn new(source: &str) -> Self {
        Self {
            chars: source.chars().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }

    fn skip_spaces(&mut self) {
        while matches!(self.peek(), Some(c) if c.is_whitespace()) {
            self.pos += 1;
        }
    }

    /// 读一个 `{...}` 分组，或单个记号（`x^2` 里的 2）。
    fn group(&mut self) -> Vec<Node> {
        self.skip_spaces();
        match self.peek() {
            Some('{') => {
                self.bump();
                let nodes = self.sequence(Stop::Brace);
                if self.peek() == Some('}') {
                    self.bump();
                }
                nodes
            }
            Some('\\') => {
                let command = self.command();
                vec![self.command_node(command)]
            }
            Some(c) => {
                self.bump();
                vec![Node::Text(c.to_string())]
            }
            None => Vec::new(),
        }
    }

    /// 读一个反斜杠命令的名字（不含反斜杠）。
    fn command(&mut self) -> String {
        self.bump();
        if let Some(c) = self.peek() {
            // `\,` 这类单字符命令
            if !c.is_alphabetic() {
                self.bump();
                return c.to_string();
            }
        }
        let mut name = String::new();
        while let Some(c) = self.peek() {
            if c.is_alphabetic() {
                name.push(c);
                self.pos += 1;
            } else {
                break;
            }
        }
        name
    }

    fn command_node(&mut self, command: String) -> Node {
        if let Some(width) = space(&command) {
            return Node::Space(width);
        }
        // `\left( \right)` 这类定界符：我们不做自动伸缩，把紧跟的符号原样吐出来。
        if matches!(
            command.as_str(),
            "left" | "right" | "big" | "Big" | "bigl" | "bigr" | "Bigl" | "Bigr" | "bigg" | "Bigg"
        ) {
            self.skip_spaces();
            if self.peek() == Some('\\') {
                let inner = self.command();
                return match symbol(&inner) {
                    Some(text) => Node::Text(text.to_string()),
                    None => Node::Text(format!("\\{inner}")),
                };
            }
            return match self.bump() {
                Some('.') => Node::Text(String::new()),
                Some(c) => Node::Text(c.to_string()),
                None => Node::Text(String::new()),
            };
        }
        let arguments = takes_arguments(&command);
        if arguments > 0 {
            return self.call(&command);
        }
        if let Some(text) = symbol(&command) {
            if text.is_empty() {
                return Node::Text(String::new());
            }
            if matches!(
                command.as_str(),
                "sum" | "prod" | "coprod" | "int" | "iint" | "iiint" | "oint" | "bigcup" | "bigcap"
            ) {
                return Node::Big {
                    symbol: text.to_string(),
                    sup: None,
                    sub: None,
                };
            }
            return Node::Text(text.to_string());
        }
        // 不认识的命令：原样显示命令名，免得内容凭空消失。
        Node::Text(format!("\\{command}"))
    }

    fn call(&mut self, command: &str) -> Node {
        match command {
            "frac" | "dfrac" | "tfrac" => {
                let num = self.group();
                let den = self.group();
                Node::Frac {
                    num: Box::new(Node::Row(num)),
                    den: Box::new(Node::Row(den)),
                }
            }
            "sqrt" => {
                self.skip_spaces();
                let mut index = None;
                if self.peek() == Some('[') {
                    self.bump();
                    let nodes = self.sequence(Stop::Bracket);
                    if self.peek() == Some(']') {
                        self.bump();
                    }
                    index = Some(Box::new(Node::Row(nodes)));
                }
                let body = self.group();
                Node::Sqrt {
                    index,
                    body: Box::new(Node::Row(body)),
                }
            }
            "ce" => {
                // 化学式按 mhchem 的常见写法处理：元素后的数字是下标，^ 与 _ 照常。
                let raw = self.raw_group();
                Node::Row(parse_chem(&raw))
            }
            "boxed" => {
                let body = self.group();
                Node::Row(body)
            }
            "text" | "mathrm" | "mathbf" | "mathit" | "operatorname" => {
                let raw = self.raw_group();
                Node::Text(raw.replace(' ', "\u{a0}"))
            }
            "vec" | "bar" | "hat" | "dot" | "ddot" | "overline" | "underline" | "tilde" => {
                let body = self.group();
                // 重音字符（U+20D7 之类）大多数中文字体没有，改画成字上方的符号。
                let mark = match command {
                    "vec" => "→",
                    "bar" | "overline" => "‾",
                    "hat" => "^",
                    "dot" => "·",
                    "ddot" => "¨",
                    "tilde" => "~",
                    _ => "",
                };
                Node::Accent {
                    mark: mark.to_string(),
                    body: Box::new(Node::Row(body)),
                }
            }
            _ => Node::Text(format!("\\{command}")),
        }
    }

    /// 原样读出花括号里的内容（化学式、`\text` 用）。
    fn raw_group(&mut self) -> String {
        self.skip_spaces();
        if self.peek() != Some('{') {
            return self.bump().map(|c| c.to_string()).unwrap_or_default();
        }
        self.bump();
        let mut depth = 1;
        let mut out = String::new();
        while let Some(c) = self.bump() {
            match c {
                '{' => {
                    depth += 1;
                    out.push(c);
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        out
    }

    /// 解析到 `stop` 为止，不消耗 stop。
    fn sequence(&mut self, stop: Stop) -> Vec<Node> {
        let mut nodes: Vec<Node> = Vec::new();
        let mut text = String::new();

        macro_rules! flush {
            () => {
                if !text.is_empty() {
                    nodes.push(Node::Text(std::mem::take(&mut text)));
                }
            };
        }

        while let Some(c) = self.peek() {
            if stop.hit(c) {
                break;
            }
            match c {
                '{' => {
                    self.bump();
                    let inner = self.sequence(Stop::Brace);
                    if self.peek() == Some('}') {
                        self.bump();
                    }
                    attach(&mut nodes, &mut text, None, None, Node::Row(inner));
                }
                '}' => break,
                '\\' => {
                    let command = self.command();
                    let node = self.command_node(command);
                    // 大型运算符的上下限要挂到它自己身上
                    if matches!(node, Node::Big { .. }) {
                        attach(&mut nodes, &mut text, None, None, node);
                    } else {
                        attach(&mut nodes, &mut text, None, None, node);
                    }
                }
                '^' | '_' => {
                    self.bump();
                    let is_sup = c == '^';
                    // 上标 / 下标挂到前一个原子：文字缓冲里的最后一段优先，
                    // 否则取最近一个排好的节点。没有原子就当成空底。
                    let target = if !text.is_empty() {
                        Node::Text(std::mem::take(&mut text))
                    } else {
                        nodes.pop().unwrap_or(Node::Text(String::new()))
                    };
                    let argument = if is_sup {
                        {
                            let arg = self.group();
                            Some(Node::Row(arg))
                        }
                    } else {
                        None
                    };
                    let subscript = if is_sup {
                        None
                    } else {
                        let arg = self.group();
                        Some(Node::Row(arg))
                    };
                    let merged = merge_script(target, argument, subscript);
                    attach(&mut nodes, &mut text, None, None, merged);
                }
                _ => {
                    self.bump();
                    if c == '~' {
                        text.push('\u{a0}');
                    } else {
                        text.push(c);
                    }
                }
            }
        }
        flush!();
        nodes
    }
}

/// 把新节点接到序列末尾；能合并的上下标合并、能拼的文字拼上。
fn attach(
    nodes: &mut Vec<Node>,
    text: &mut String,
    _sup: Option<Node>,
    _sub: Option<Node>,
    node: Node,
) {
    if !text.is_empty() {
        nodes.push(Node::Text(std::mem::take(text)));
    }
    nodes.push(node);
}

/// 把一个上标 / 下标并进已有节点：底是 Script 就补上缺的那一侧。
fn merge_script(base: Node, sup: Option<Node>, sub: Option<Node>) -> Node {
    let sup = sup.map(Box::new);
    let sub = sub.map(Box::new);
    match base {
        Node::Script {
            base,
            sup: old_sup,
            sub: old_sub,
        } => Node::Script {
            base,
            sup: sup.or(old_sup),
            sub: sub.or(old_sub),
        },
        Node::Big {
            symbol,
            sup: s,
            sub: b,
        } => Node::Big {
            symbol,
            sup: sup.or(s),
            sub: sub.or(b),
        },
        other => Node::Script {
            base: Box::new(other),
            sup,
            sub,
        },
    }
}

/// 化学式：元素符号后的数字变下标，`^` 后面是电荷，常见的箭头写法换成箭头。
fn parse_chem(raw: &str) -> Vec<Node> {
    let mut nodes: Vec<Node> = Vec::new();
    let mut text = String::new();
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;

    macro_rules! flush {
        () => {
            if !text.is_empty() {
                nodes.push(Node::Text(std::mem::take(&mut text)));
            }
        };
    }

    while i < chars.len() {
        let c = chars[i];
        // 箭头
        if c == '-' && chars.get(i + 1) == Some(&'>') {
            flush!();
            nodes.push(Node::Text("→".to_string()));
            i += 2;
            continue;
        }
        if c == '=' && chars.get(i + 1) == Some(&'>') {
            flush!();
            nodes.push(Node::Text("→".to_string()));
            i += 2;
            continue;
        }
        if c == '<' && chars.get(i + 1) == Some(&'=') && chars.get(i + 2) == Some(&'>') {
            flush!();
            nodes.push(Node::Text("⇌".to_string()));
            i += 3;
            continue;
        }
        if c == '<' && chars.get(i + 1) == Some(&'-') && chars.get(i + 2) == Some(&'>') {
            flush!();
            nodes.push(Node::Text("⇌".to_string()));
            i += 3;
            continue;
        }
        // 气体 / 沉淀：mhchem 写成 H2 ^ 或 BaSO4 v
        if c == 'v' && (i + 1 == chars.len() || chars[i + 1] == ' ') {
            flush!();
            nodes.push(Node::Text("↓".to_string()));
            i += 1;
            continue;
        }
        // 数字跟着元素走：直接变成前一个原子的下标
        if c.is_ascii_digit() {
            let mut number = String::new();
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                number.push(chars[i]);
                i += 1;
            }
            // 处于一个物种的开头（空格之后、`+` 或箭头之后）的数字是计量系数，
            // 要和元素一样用正文字号，不能挂成下标。
            let fresh = text.trim().is_empty()
                && match nodes.last() {
                    None => true,
                    Some(Node::Text(t)) => {
                        let t = t.trim();
                        t.is_empty() || t == "+" || t == "→" || t == "⇌"
                    }
                    Some(_) => false,
                };
            flush!();
            if fresh {
                nodes.push(Node::Text(number));
                continue;
            }
            let sub = Node::Text(number);
            if nodes.is_empty() {
                nodes.push(sub);
            } else {
                let base = nodes.pop().unwrap();
                nodes.push(merge_script(base, None, Some(sub)));
            }
            continue;
        }
        // 电荷：^ 后面跟 2+ / - / 等
        if c == '^' {
            i += 1;
            let mut charge = String::new();
            while i < chars.len()
                && (chars[i].is_ascii_digit() || chars[i] == '+' || chars[i] == '-')
            {
                charge.push(chars[i]);
                i += 1;
            }
            flush!();
            let sup = Node::Text(charge);
            if nodes.is_empty() {
                nodes.push(sup);
            } else {
                let base = nodes.pop().unwrap();
                nodes.push(merge_script(base, Some(sup), None));
            }
            continue;
        }
        // 分组括号里的数字同样当系数前缀，这里保持原样即可
        text.push(c);
        i += 1;
    }
    flush!();
    nodes
}

/// 解析整段公式文本。
pub fn parse(source: &str) -> Vec<Node> {
    let mut parser = Parser::new(source);
    parser.sequence(Stop::Eof)
}

/// 画一行公式。`size` 是主字号，`baseline` 是基线相对画布顶的距离。
/// `box_width` 是画布宽度：内容按真实字宽量过之后在画布里居中，
/// 免得布局阶段的宽度估算偏大时，多出来的空隙全堆在公式右边。
pub fn paint(
    p: &mut Painter<'_>,
    nodes: &[Node],
    size: f32,
    color: Color,
    baseline: f32,
    display: bool,
    box_width: f32,
) {
    let total: f32 = nodes
        .iter()
        .map(|node| dim_of(p, node, size, display).w)
        .sum();
    let mut x = ((box_width - total) / 2.0).max(0.0);
    for node in nodes {
        let dim = dim_of(p, node, size, display);
        put(p, node, size, color, x, baseline, display);
        x += dim.w;
    }
}

fn font(size: f32) -> Font {
    Font::new(FontKind::Math, size)
}

/// 画布上一点的尺寸（用真实字宽量，和布局阶段的估算无关）。
fn dim_of(p: &Painter<'_>, node: &Node, size: f32, display: bool) -> Dim {
    let line_up = size * 0.80;
    let line_down = size * 0.26;
    match node {
        Node::Row(items) => {
            let mut width = 0.0;
            let (mut up, mut down) = (line_up, line_down);
            for item in items {
                let d = dim_of(p, item, size, display);
                width += d.w;
                up = up.max(d.up);
                down = down.max(d.down);
            }
            Dim { w: width, up, down }
        }
        Node::Text(text) => Dim {
            w: p.measure(font(size), text),
            up: line_up,
            down: line_down,
        },
        Node::Space(ratio) => Dim {
            w: size * ratio,
            up: 0.0,
            down: 0.0,
        },
        Node::Script { base, sup, sub } => {
            let base = dim_of(p, base, size, display);
            let small = size * SCRIPT_SCALE;
            let width = base.w;
            let (mut up, mut down) = (base.up, base.down);
            let mut script_width = 0.0f32;
            if let Some(sup) = sup {
                let d = dim_of(p, sup, small, display);
                script_width = script_width.max(d.w);
                up = up.max(d.up + size * SUP_SHIFT);
            }
            if let Some(sub) = sub {
                let d = dim_of(p, sub, small, display);
                script_width = script_width.max(d.w);
                down = down.max(d.down + size * SUB_SHIFT);
            }
            Dim {
                w: width
                    + if script_width > 0.0 {
                        script_width + 0.5
                    } else {
                        0.0
                    },
                up,
                down,
            }
        }
        Node::Frac { num, den } => {
            let small = size * FRAC_SCALE;
            let num = dim_of(p, num, small, display);
            let den = dim_of(p, den, small, display);
            let axis = size * 0.28;
            Dim {
                w: num.w.max(den.w) + size * 0.4,
                up: axis + num.h() + size * 0.10,
                down: axis + den.h() + size * 0.10,
            }
        }
        Node::Sqrt { index, body } => {
            let body = dim_of(p, body, size, display);
            let index_width = index
                .as_ref()
                .map(|n| dim_of(p, n, size * 0.55, display).w * 0.8)
                .unwrap_or(0.0);
            Dim {
                w: index_width + size * 0.62 + body.w + size * 0.12,
                up: body.up + size * 0.20,
                down: body.down,
            }
        }
        Node::Big { symbol, sup, sub } => {
            let small = size * SCRIPT_SCALE;
            let symbol_width = p.measure(font(size * 1.35), symbol);
            let (mut up, mut down) = (size * 1.15, size * 0.35);
            let mut width = symbol_width;
            if let Some(sup) = sup {
                let d = dim_of(p, sup, small, display);
                up = size * 1.15 + d.h();
                width = width.max(d.w);
            }
            if let Some(sub) = sub {
                let d = dim_of(p, sub, small, display);
                down = size * 0.35 + d.h();
                width = width.max(d.w);
            }
            Dim { w: width, up, down }
        }
        Node::Accent { mark, body } => {
            let body = dim_of(p, body, size, display);
            Dim {
                w: body.w.max(p.measure(font(size * 0.75), mark)),
                up: body.up + size * 0.30,
                down: body.down,
            }
        }
    }
}

/// 在 `(x, baseline)` 处画出节点，返回画完后的 x。
fn put(
    p: &mut Painter<'_>,
    node: &Node,
    size: f32,
    color: Color,
    x: f32,
    baseline: f32,
    display: bool,
) -> f32 {
    let top = baseline - size * 0.80;
    match node {
        Node::Row(items) => {
            let mut cursor = x;
            for item in items {
                cursor = put(p, item, size, color, cursor, baseline, display);
            }
            cursor
        }
        Node::Text(text) => {
            if !text.is_empty() {
                p.text(font(size), (x, top), text, color);
            }
            let width = p.measure(font(size), text);
            x + width
        }
        Node::Space(ratio) => x + size * ratio,
        Node::Script { base, sup, sub } => {
            let base_dim = dim_of(p, base, size, display);
            let after = put(p, base, size, color, x, baseline, display);
            let small = size * SCRIPT_SCALE;
            let script_x = after + 0.5;
            let mut script_width = 0.0f32;
            if let Some(sup) = sup {
                let d = dim_of(p, sup, small, display);
                put(
                    p,
                    sup,
                    small,
                    color,
                    script_x,
                    baseline - size * SUP_SHIFT,
                    display,
                );
                script_width = script_width.max(d.w);
            }
            if let Some(sub) = sub {
                let d = dim_of(p, sub, small, display);
                put(
                    p,
                    sub,
                    small,
                    color,
                    script_x,
                    baseline + size * SUB_SHIFT,
                    display,
                );
                script_width = script_width.max(d.w);
            }
            x + base_dim.w
                + if script_width > 0.0 {
                    script_width + 0.5
                } else {
                    0.0
                }
        }
        Node::Frac { num, den } => {
            let small = size * FRAC_SCALE;
            let num_dim = dim_of(p, num, small, display);
            let den_dim = dim_of(p, den, small, display);
            let width = num_dim.w.max(den_dim.w);
            let axis = size * 0.28;
            let num_baseline = baseline - axis - size * 0.10 - num_dim.down;
            let den_baseline = baseline + axis + size * 0.10 + den_dim.up;
            put(
                p,
                num,
                small,
                color,
                x + (width - num_dim.w) / 2.0,
                num_baseline,
                display,
            );
            put(
                p,
                den,
                small,
                color,
                x + (width - den_dim.w) / 2.0,
                den_baseline,
                display,
            );
            let line_y = baseline - axis;
            p.line(
                (x + size * 0.05, line_y),
                (x + width + size * 0.05, line_y),
                (size * 0.06).max(1.0),
                color,
            );
            x + width + size * 0.4
        }
        Node::Sqrt { index, body } => {
            let body_dim = dim_of(p, body, size, display);
            let mut cursor = x;
            if let Some(index) = index {
                let small = size * 0.55;
                let d = dim_of(p, index, small, display);
                put(
                    p,
                    index,
                    small,
                    color,
                    cursor,
                    baseline - size * 0.34,
                    display,
                );
                cursor += d.w * 0.75;
            }
            // 根号：用字符画竖钩，再用一条线拉出上横。
            p.text(
                font(size * 1.25),
                (cursor, baseline - size * 1.02),
                "√",
                color,
            );
            let start = cursor + size * 0.60;
            let end = start + body_dim.w + size * 0.10;
            let line_y = baseline - body_dim.up - size * 0.16;
            p.line(
                (start, line_y),
                (end, line_y),
                (size * 0.06).max(1.0),
                color,
            );
            put(p, body, size, color, start + size * 0.06, baseline, display);
            end + size * 0.06
        }
        Node::Big { symbol, sup, sub } => {
            let small = size * SCRIPT_SCALE;
            let symbol_width = p.measure(font(size * 1.35), symbol);
            let sup_dim = sup.as_ref().map(|n| dim_of(p, n, small, display));
            let sub_dim = sub.as_ref().map(|n| dim_of(p, n, small, display));
            let width = symbol_width
                .max(sup_dim.map_or(0.0, |d| d.w))
                .max(sub_dim.map_or(0.0, |d| d.w));
            let symbol_x = x + (width - symbol_width) / 2.0;
            p.text(
                font(size * 1.35),
                (symbol_x, top - size * 0.18),
                symbol,
                color,
            );
            if let (Some(sup), Some(dim)) = (sup, sup_dim) {
                put(
                    p,
                    sup,
                    small,
                    color,
                    x + (width - dim.w) / 2.0,
                    baseline - size * 1.15 - dim.down,
                    display,
                );
            }
            if let (Some(sub), Some(dim)) = (sub, sub_dim) {
                put(
                    p,
                    sub,
                    small,
                    color,
                    x + (width - dim.w) / 2.0,
                    baseline + size * 1.15 + dim.up,
                    display,
                );
            }
            x + width
        }
        Node::Accent { mark, body } => {
            let body_dim = dim_of(p, body, size, display);
            let mark_width = p.measure(font(size * 0.75), mark);
            p.text(
                font(size * 0.75),
                (x + (body_dim.w - mark_width) / 2.0, top - size * 0.26),
                mark,
                color,
            );
            put(p, body, size, color, x, baseline, display);
            x + body_dim.w.max(mark_width)
        }
    }
}

/// 一个公式盒子的尺寸：宽、基线以上高度、基线以下高度。
#[derive(Clone, Copy, Debug)]
pub struct Dim {
    pub w: f32,
    pub up: f32,
    pub down: f32,
}

impl Dim {
    pub fn h(&self) -> f32 {
        self.up + self.down
    }
}

/// 布局用的宽度估算（CPUI 的空画布尺寸得先定下来，不能等测量）。
/// `slack` 是给块级公式留的余量：估宽了只是右侧留白，估窄了会裁掉内容。
pub fn measure(nodes: &[Node], size: f32, slack: bool) -> Dim {
    let dim = match nodes.len() {
        0 => Dim {
            w: 0.0,
            up: 0.0,
            down: 0.0,
        },
        1 => measure_node(&nodes[0], size),
        _ => measure_node(&Node::Row(nodes.to_vec()), size),
    };
    if slack {
        // 宽度留一点点余量即可：留太多会让整块居中时内容看起来偏左。
        Dim {
            w: dim.w * 1.02 + 3.0,
            up: dim.up + 1.0,
            down: dim.down + 1.0,
        }
    } else {
        dim
    }
}

fn measure_node(node: &Node, size: f32) -> Dim {
    let line_up = size * 0.80;
    let line_down = size * 0.26;
    match node {
        Node::Row(items) => {
            let mut width = 0.0;
            let (mut up, mut down) = (line_up, line_down);
            for item in items {
                let d = measure_node(item, size);
                width += d.w;
                up = up.max(d.up);
                down = down.max(d.down);
            }
            Dim { w: width, up, down }
        }
        Node::Text(text) => Dim {
            w: estimate_text(text, size),
            up: line_up,
            down: line_down,
        },
        Node::Space(ratio) => Dim {
            w: size * ratio,
            up: 0.0,
            down: 0.0,
        },
        Node::Script { base, sup, sub } => {
            let base = measure_node(base, size);
            let small = size * SCRIPT_SCALE;
            let mut width = base.w;
            let mut up = base.up;
            let mut down = base.down;
            if let Some(sup) = sup {
                let d = measure_node(sup, small);
                width = width.max(base.w + d.w + 0.5);
                up = up.max(d.up + size * SUP_SHIFT);
            }
            if let Some(sub) = sub {
                let d = measure_node(sub, small);
                width = width.max(base.w + d.w + 0.5);
                down = down.max(d.down + size * SUB_SHIFT);
            }
            Dim { w: width, up, down }
        }
        Node::Frac { num, den } => {
            let num = measure_node(num, size * FRAC_SCALE);
            let den = measure_node(den, size * FRAC_SCALE);
            let axis = size * 0.28;
            Dim {
                w: num.w.max(den.w) + size * 0.4,
                up: axis + num.h() + size * 0.10,
                down: axis + den.h() + size * 0.10,
            }
        }
        Node::Sqrt { index, body } => {
            let body = measure_node(body, size);
            let index_width = index
                .as_ref()
                .map(|n| measure_node(n, size * 0.55).w * 0.8)
                .unwrap_or(0.0);
            Dim {
                w: index_width + size * 0.62 + body.w + size * 0.12,
                up: body.up + size * 0.20,
                down: body.down,
            }
        }
        Node::Big { symbol, sup, sub } => {
            let small = size * SCRIPT_SCALE;
            let symbol_width = estimate_text(symbol, size * 1.35);
            let mut up = size * 1.15;
            let mut down = size * 0.35;
            let mut width = symbol_width;
            if let Some(sup) = sup {
                let d = measure_node(sup, small);
                up = size * 1.15 + d.h();
                width = width.max(d.w);
            }
            if let Some(sub) = sub {
                let d = measure_node(sub, small);
                down = size * 0.35 + d.h();
                width = width.max(d.w);
            }
            Dim { w: width, up, down }
        }
        Node::Accent { mark, body } => {
            let body = measure_node(body, size);
            let mark_width = estimate_text(mark, size * 0.75);
            Dim {
                w: body.w.max(mark_width),
                up: body.up + size * 0.30,
                down: body.down,
            }
        }
    }
}

fn estimate_text(text: &str, size: f32) -> f32 {
    text.chars()
        .map(|c| {
            if c.is_ascii() {
                size * 0.56
            } else {
                size * 0.98
            }
        })
        .sum()
}

/// 纯文本近似：状态栏、日志这类只需要「大概能读懂」的地方用。
#[allow(dead_code)]
pub fn to_plain(nodes: &[Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        match node {
            Node::Row(items) => out.push_str(&to_plain(items)),
            Node::Text(text) => out.push_str(text),
            Node::Space(ratio) => out.push_str(if *ratio > 0.9 { "  " } else { " " }),
            Node::Script { base, sup, sub } => {
                out.push_str(&to_plain(std::slice::from_ref(base)));
                if let Some(sub) = sub {
                    out.push_str(&to_plain(std::slice::from_ref(sub)));
                }
                if let Some(sup) = sup {
                    out.push_str(&to_plain(std::slice::from_ref(sup)));
                }
            }
            Node::Frac { num, den } => {
                out.push('(');
                out.push_str(&to_plain(std::slice::from_ref(num)));
                out.push_str(")/(");
                out.push_str(&to_plain(std::slice::from_ref(den)));
                out.push(')');
            }
            Node::Sqrt { body, .. } => {
                out.push('√');
                out.push('(');
                out.push_str(&to_plain(std::slice::from_ref(body)));
                out.push(')');
            }
            Node::Big { symbol, sup, sub } => {
                out.push_str(symbol);
                if let Some(sub) = sub {
                    out.push('_');
                    out.push_str(&to_plain(std::slice::from_ref(sub)));
                }
                if let Some(sup) = sup {
                    out.push('^');
                    out.push_str(&to_plain(std::slice::from_ref(sup)));
                }
            }
            Node::Accent { mark, body } => {
                out.push_str(&to_plain(std::slice::from_ref(body)));
                out.push_str(mark);
            }
        }
    }
    out
}

/// 把公式转成 MathML：PDF 导出交给浏览器排版时用，Chromium 内核原生支持。
pub fn to_mathml(nodes: &[Node]) -> String {
    let mut out = String::from("<math><mrow>");
    for node in nodes {
        mathml_node(&mut out, node);
    }
    out.push_str("</mrow></math>");
    out
}

fn mathml_node(out: &mut String, node: &Node) {
    match node {
        Node::Row(items) => {
            out.push_str("<mrow>");
            for item in items {
                mathml_node(out, item);
            }
            out.push_str("</mrow>");
        }
        Node::Text(text) => mathml_text(out, text),
        Node::Space(ratio) => {
            let width = format!("{:.3}em", ratio);
            out.push_str(&format!(r#"<mspace width="{width}"/>"#));
        }
        Node::Script { base, sup, sub } => match (sup, sub) {
            (Some(sup), Some(sub)) => {
                out.push_str("<msubsup><mrow>");
                mathml_node(out, base);
                out.push_str("</mrow><mrow>");
                mathml_node(out, sub);
                out.push_str("</mrow><mrow>");
                mathml_node(out, sup);
                out.push_str("</mrow></msubsup>");
            }
            (Some(sup), None) => {
                out.push_str("<msup><mrow>");
                mathml_node(out, base);
                out.push_str("</mrow><mrow>");
                mathml_node(out, sup);
                out.push_str("</mrow></msup>");
            }
            (None, Some(sub)) => {
                out.push_str("<msub><mrow>");
                mathml_node(out, base);
                out.push_str("</mrow><mrow>");
                mathml_node(out, sub);
                out.push_str("</mrow></msub>");
            }
            (None, None) => mathml_node(out, base),
        },
        Node::Frac { num, den } => {
            out.push_str("<mfrac><mrow>");
            mathml_node(out, num);
            out.push_str("</mrow><mrow>");
            mathml_node(out, den);
            out.push_str("</mrow></mfrac>");
        }
        Node::Sqrt { index, body } => match index {
            Some(index) => {
                out.push_str("<mroot><mrow>");
                mathml_node(out, body);
                out.push_str("</mrow><mrow>");
                mathml_node(out, index);
                out.push_str("</mrow></mroot>");
            }
            None => {
                out.push_str("<msqrt><mrow>");
                mathml_node(out, body);
                out.push_str("</mrow></msqrt>");
            }
        },
        Node::Big { symbol, sup, sub } => {
            let op = format!(r#"<mo largeop="true">{}</mo>"#, escape_mathml(symbol));
            match (sup, sub) {
                (Some(sup), Some(sub)) => {
                    out.push_str("<munderover>");
                    out.push_str(&op);
                    out.push_str("<mrow>");
                    mathml_node(out, sub);
                    out.push_str("</mrow><mrow>");
                    mathml_node(out, sup);
                    out.push_str("</mrow></munderover>");
                }
                (Some(sup), None) => {
                    out.push_str("<mover>");
                    out.push_str(&op);
                    out.push_str("<mrow>");
                    mathml_node(out, sup);
                    out.push_str("</mrow></mover>");
                }
                (None, Some(sub)) => {
                    out.push_str("<munder>");
                    out.push_str(&op);
                    out.push_str("<mrow>");
                    mathml_node(out, sub);
                    out.push_str("</mrow></munder>");
                }
                (None, None) => out.push_str(&op),
            }
        }
        Node::Accent { mark, body } => {
            out.push_str(r#"<mover accent="true"><mrow>"#);
            mathml_node(out, body);
            out.push_str("</mrow><mo>");
            out.push_str(&escape_mathml(mark));
            out.push_str("</mo></mover>");
        }
    }
}

/// 文本按字类切段：字母进 `mi`，数字进 `mn`，其余进 `mo`。
fn mathml_text(out: &mut String, text: &str) {
    let mut current = String::new();
    let mut class = '\0';
    let flush = |current: &mut String, class: char, out: &mut String| {
        if current.is_empty() {
            return;
        }
        let tag = match class {
            'i' => "mi",
            'n' => "mn",
            _ => "mo",
        };
        out.push('<');
        out.push_str(tag);
        out.push('>');
        out.push_str(&escape_mathml(current));
        out.push_str("</");
        out.push_str(tag);
        out.push('>');
        current.clear();
    };
    for ch in text.chars() {
        let kind = if ch.is_alphabetic() {
            'i'
        } else if ch.is_ascii_digit() || ch == '.' {
            'n'
        } else {
            'o'
        };
        if kind != class {
            flush(&mut current, class, out);
            class = kind;
        }
        current.push(ch);
    }
    flush(&mut current, class, out);
}

fn escape_mathml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 递归找上标 / 下标（`\ce{}` 会包一层 Row）。
    fn has_script(nodes: &[Node], want_sup: bool) -> bool {
        nodes.iter().any(|node| match node {
            Node::Script { base, sup, sub } => {
                let here = if want_sup {
                    sup.is_some()
                } else {
                    sub.is_some()
                };
                here || has_script(std::slice::from_ref(base), want_sup)
            }
            Node::Row(items) => has_script(items, want_sup),
            _ => false,
        })
    }

    #[test]
    fn parses_superscript_and_subscript() {
        let nodes = parse("x^2 + a_1");
        let plain = to_plain(&nodes);
        assert!(plain.contains('2') && plain.contains('1'), "{plain}");
        assert!(
            nodes
                .iter()
                .any(|n| matches!(n, Node::Script { sup: Some(_), .. })),
            "应当有上标节点"
        );
        assert!(
            nodes
                .iter()
                .any(|n| matches!(n, Node::Script { sub: Some(_), .. })),
            "应当有下标节点"
        );
    }

    #[test]
    fn parses_fraction() {
        let nodes = parse(r"\frac{a+b}{2}");
        assert!(
            matches!(nodes.first(), Some(Node::Frac { .. })),
            "{nodes:?}"
        );
    }

    #[test]
    fn parses_sqrt_with_index() {
        let nodes = parse(r"\sqrt[3]{x}");
        match nodes.first() {
            Some(Node::Sqrt { index, .. }) => assert!(index.is_some()),
            other => panic!("期望根号，得到 {other:?}"),
        }
    }

    #[test]
    fn maps_greek_and_symbols() {
        let nodes = parse(r"\alpha + \beta \le \infty");
        let plain = to_plain(&nodes);
        assert!(plain.contains('α') && plain.contains('β'), "{plain}");
        assert!(plain.contains('≤') && plain.contains('∞'), "{plain}");
    }

    #[test]
    fn big_operator_keeps_limits() {
        let nodes = parse(r"\sum_{i=1}^{n} i");
        match nodes.iter().find(|n| matches!(n, Node::Big { .. })) {
            Some(Node::Big { sup, sub, .. }) => {
                assert!(sup.is_some() && sub.is_some(), "上下限都要留");
            }
            other => panic!("期望大型运算符，得到 {other:?}"),
        }
    }

    #[test]
    fn chemistry_makes_subscripts() {
        let nodes = parse(r"\ce{H2O + CO2 -> H2CO3}");
        let plain = to_plain(&nodes);
        assert!(plain.contains('2') && plain.contains('3'), "{plain}");
        assert!(plain.contains('→'), "箭头要转出来：{plain}");
        assert!(
            has_script(&nodes, false),
            "元素后的数字应当是下标：{nodes:?}"
        );
    }

    #[test]
    fn chemistry_charge_is_superscript() {
        let nodes = parse(r"\ce{SO4^2-}");
        assert!(has_script(&nodes, true), "电荷应当是上标：{nodes:?}");
    }

    #[test]
    fn unknown_command_is_shown_as_text() {
        let nodes = parse(r"\notacommand");
        assert_eq!(to_plain(&nodes), r"\notacommand");
    }

    #[test]
    fn exports_mathml_for_pdf() {
        let nodes = parse(r"\frac{a}{b} + \sqrt{x^2} + \sum_{i=1}^{n} i");
        let ml = to_mathml(&nodes);
        assert!(ml.starts_with("<math><mrow>"), "{ml}");
        assert!(ml.contains("<mfrac>"), "{ml}");
        assert!(ml.contains("<msqrt>"), "{ml}");
        assert!(ml.contains("<munderover>"), "{ml}");
        assert!(ml.contains("<msup>"), "{ml}");
    }

    #[test]
    fn exports_chemistry_mathml() {
        let nodes = parse(r"\ce{H2SO4}");
        let ml = to_mathml(&nodes);
        assert!(ml.contains("<msub>"), "化学式要有下标：{ml}");
    }

    #[test]
    fn plain_symbols_pass_through() {
        let nodes = parse("α β γ ∑ ∫ ∈ °");
        assert_eq!(to_plain(&nodes), "α β γ ∑ ∫ ∈ °");
    }
}
