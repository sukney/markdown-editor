//! 导出 PDF：把 Markdown 转成带样式的 HTML，交给系统中的 Chromium 内核（Edge / Chrome）
//! 以无头模式打印成 PDF。
//!
//! 之所以不用 PDF 库自己排版：中文要嵌字体、还要处理换行与分页，交给浏览器既省事，
//! 排版质量也更好，而且 Windows 自带 Edge，不额外依赖网络。

use std::path::{Path, PathBuf};
use std::process::Command;

/// 目标 PDF 的默认位置：与 Markdown 同目录、同名的 `.pdf`。
pub fn suggested_path(document: &Path) -> PathBuf {
    document.with_extension("pdf")
}

/// 导出一份 PDF。`base_dir` 用来把相对路径的图片解析成绝对路径。
pub fn export_pdf(
    source: &str,
    title: &str,
    base_dir: Option<&Path>,
    target: &Path,
) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| format!("创建目录失败：{err}"))?;
        }
    }

    let browser = find_browser()?;
    let html = to_html(source, title, base_dir);

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let work = std::env::temp_dir().join(format!("markdown-editor-{stamp}"));
    std::fs::create_dir_all(&work).map_err(|err| format!("创建临时目录失败：{err}"))?;
    let page = work.join("document.html");
    std::fs::write(&page, html.as_bytes()).map_err(|err| format!("写入临时 HTML 失败：{err}"))?;

    // PDF 里若已存在同名文件，先删掉，避免把旧的当成新的。
    let _ = std::fs::remove_file(target);

    let profile = work.join("profile");
    let url = file_url(&page);
    let pdf_arg = format!("--print-to-pdf={}", target.display());

    let mut last_error = String::new();
    for headless in ["--headless=new", "--headless"] {
        let output = Command::new(&browser)
            .arg(headless)
            .args([
                "--disable-gpu",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "--disable-sync",
                "--no-pdf-header-footer",
                &pdf_arg,
            ])
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(&url)
            .output();

        match output {
            Ok(output) => {
                let produced = std::fs::metadata(target).map(|m| m.len()).unwrap_or(0);
                if produced > 400 {
                    let _ = std::fs::remove_dir_all(&work);
                    return Ok(());
                }
                let stderr = String::from_utf8_lossy(&output.stderr);
                last_error = stderr
                    .lines()
                    .find(|line| line.contains("ERROR") || line.contains("Error"))
                    .unwrap_or("浏览器没有生成 PDF")
                    .trim()
                    .to_string();
            }
            Err(err) => last_error = format!("无法启动浏览器：{err}"),
        }
    }

    let _ = std::fs::remove_dir_all(&work);
    Err(format!("导出失败：{last_error}"))
}

/// 一个公式对应的 HTML 片段：块级公式单独居中占一行。
fn math_html(tex: &str, display: bool) -> String {
    let nodes = crate::math::parse(tex);
    let mathml = crate::math::to_mathml(&nodes);
    if display {
        format!(r#"<div class="math-block">{mathml}</div>"#)
    } else {
        format!(r#"<span class="math-inline">{mathml}</span>"#)
    }
}

/// 找一个可用的 Chromium 内核浏览器（Edge 优先，其次 Chrome）。
fn find_browser() -> Result<PathBuf, String> {
    if let Ok(path) = std::env::var("MARKDOWN_EDITOR_BROWSER") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Ok(path);
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    for root in [
        std::env::var_os("ProgramFiles(x86)"),
        std::env::var_os("ProgramFiles"),
        std::env::var_os("LOCALAPPDATA"),
    ]
    .into_iter()
    .flatten()
    {
        let root = PathBuf::from(root);
        candidates.push(root.join("Microsoft/Edge/Application/msedge.exe"));
        candidates.push(root.join("Google/Chrome/Application/chrome.exe"));
        candidates.push(root.join("Chromium/Application/chrome.exe"));
    }
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| "没找到 Edge 或 Chrome，无法打印 PDF".to_string())
}

/// 组装自带样式的 HTML 文档。
fn to_html(source: &str, title: &str, base_dir: Option<&Path>) -> String {
    use pulldown_cmark::{Event, Options, Parser, html};

    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_MATH);

    let parser = Parser::new_ext(source, options).map(|event| match event {
        // 公式交给浏览器的 MathML 排版：Chromium 内核原生支持，PDF 里是真正的公式。
        Event::InlineMath(tex) => Event::Html(math_html(&tex, false).into()),
        Event::DisplayMath(tex) => Event::Html(math_html(&tex, true).into()),
        other => other,
    });
    let mut body = String::new();
    html::push_html(&mut body, parser);
    if let Some(dir) = base_dir {
        body = resolve_images(&body, dir);
    }

    format!(
        "<!doctype html>\n<html lang=\"zh-CN\">\n<head>\n<meta charset=\"utf-8\">\n\
<title>{title}</title>\n<style>{css}</style>\n</head>\n<body>\n{body}\n</body>\n</html>\n",
        title = escape_html(title),
        css = CSS,
        body = body,
    )
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// 把 `<img src="相对/路径.png">` 换成绝对 file URL，PDF 里才能取到本地图片。
fn resolve_images(html: &str, base_dir: &Path) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(index) = rest.find("src=\"") {
        let (head, tail) = rest.split_at(index + 5);
        out.push_str(head);
        let Some(end) = tail.find('"') else {
            out.push_str(tail);
            return out;
        };
        let (value, after) = tail.split_at(end);
        let absolute = value.starts_with("http://")
            || value.starts_with("https://")
            || value.starts_with("data:")
            || value.starts_with("file://");
        if absolute || value.is_empty() {
            out.push_str(value);
        } else {
            out.push_str(&file_url(&base_dir.join(value)));
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// 路径 → `file:///C:/...` 形式的 URL（非 ASCII 与空格都做百分号编码）。
///
/// 这里用 [`std::path::absolute`] 而不是 `canonicalize`：后者在 Windows 上会加 `\\?\` 前缀，
/// 编码后变成 `%3F`，浏览器就打不开这个地址了。
fn file_url(path: &Path) -> String {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut slashed = absolute.to_string_lossy().replace('\\', "/");
    if !slashed.starts_with('/') {
        slashed.insert(0, '/');
    }
    let mut url = String::from("file://");
    for byte in slashed.bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'/' | b':');
        if keep {
            url.push(byte as char);
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

const CSS: &str = r#"
@page { size: A4; margin: 18mm 16mm 16mm 16mm; }
* { box-sizing: border-box; }
body {
  margin: 0;
  font-family: "Microsoft YaHei", "PingFang SC", "Hiragino Sans GB", "Segoe UI", system-ui, sans-serif;
  font-size: 11pt;
  line-height: 1.75;
  color: #1f2328;
  -webkit-print-color-adjust: exact;
  print-color-adjust: exact;
}
h1, h2, h3, h4, h5, h6 { line-height: 1.35; font-weight: 600; margin: 1.2em 0 .5em; break-after: avoid; }
h1 { font-size: 22pt; margin-top: 0; padding-bottom: .25em; border-bottom: 1px solid #d8dee4; }
h2 { font-size: 17pt; padding-bottom: .2em; border-bottom: 1px solid #eaeef2; }
h3 { font-size: 14pt; }
h4 { font-size: 12pt; }
h5, h6 { font-size: 11pt; color: #57606a; }
p { margin: .6em 0; }
a { color: #0b64d6; text-decoration: none; }
strong { font-weight: 600; }
code {
  font-family: "Cascadia Mono", Consolas, "Courier New", monospace;
  font-size: .88em;
  background: #f2f4f7;
  padding: .1em .35em;
  border-radius: 4px;
  word-break: break-word;
}
pre {
  background: #f6f8fa;
  border: 1px solid #eaeef2;
  border-radius: 6px;
  padding: 10px 12px;
  overflow: hidden;
  white-space: pre-wrap;
  word-break: break-word;
  break-inside: avoid;
}
pre code { background: none; padding: 0; font-size: .86em; line-height: 1.6; }
blockquote {
  margin: .8em 0;
  padding: .1em 0 .1em 12px;
  border-left: 3px solid #d0d7de;
  color: #57606a;
  break-inside: avoid;
}
ul, ol { margin: .6em 0; padding-left: 1.6em; }
li { margin: .2em 0; }
li > input[type="checkbox"] { margin-right: .45em; vertical-align: middle; }
.math-inline, .math-block { font-family: "Cambria Math", "Segoe UI Symbol", serif; }
.math-inline math { font-size: 1.05em; }
.math-block {
  margin: .9em 0;
  text-align: center;
  break-inside: avoid;
}
.math-block math { font-size: 1.15em; }
li.task-list-item, li:has(> input[type="checkbox"]) { list-style: none; margin-left: -1.2em; }
table {
  border-collapse: collapse;
  width: 100%;
  margin: .8em 0;
  font-size: .95em;
  break-inside: avoid;
}
th, td { border: 1px solid #d0d7de; padding: 6px 10px; text-align: left; vertical-align: top; }
th { background: #f6f8fa; font-weight: 600; }
tr { break-inside: avoid; }
img { max-width: 100%; height: auto; }
hr { border: none; border-top: 1px solid #d8dee4; margin: 1.4em 0; }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_has_body_and_title() {
        let html = to_html("# 标题\n\n正文 **粗**", "我的文档", None);
        assert!(html.contains("<h1>标题</h1>"));
        assert!(html.contains("<strong>粗</strong>"));
        assert!(html.contains("<title>我的文档</title>"));
        assert!(html.contains("@page"));
    }

    #[test]
    fn title_is_escaped() {
        assert_eq!(escape_html("a<b>&\"c\""), "a&lt;b&gt;&amp;&quot;c&quot;");
    }

    #[test]
    fn relative_images_become_file_urls() {
        let html = resolve_images(
            "<p><img src=\"图片/a b.png\" alt=\"x\"></p>",
            Path::new("C:/docs"),
        );
        assert!(html.contains("file:///"), "{html}");
        assert!(!html.contains("src=\"图片"), "{html}");
        // 空格与中文都编码了
        assert!(html.contains("%20"), "{html}");
        assert!(html.contains("%E5%9B%BE"), "{html}");
    }

    /// 已存在的真实文件也要得到干净的文件 URL（不能带 `%3F` 这种转义后的 `\\?\` 前缀）。
    #[test]
    fn existing_files_get_clean_file_urls() {
        let path = std::env::temp_dir().join("cpui url test/有 空格.html");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "x").unwrap();
        let url = file_url(&path);
        assert!(url.starts_with("file:///"), "{url}");
        assert!(!url.contains("%3F"), "{url}");
        assert!(!url.contains('?'), "{url}");
        assert!(!url.contains('\\'), "{url}");
        assert!(url.ends_with(".html"), "{url}");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn remote_images_are_left_alone() {        let html = resolve_images("<img src=\"https://x/y.png\">", Path::new("C:/docs"));
        assert_eq!(html, "<img src=\"https://x/y.png\">");
    }

    #[test]
    fn suggested_path_swaps_extension() {
        assert_eq!(
            suggested_path(Path::new("D:/notes/a.md")),
            PathBuf::from("D:/notes/a.pdf")
        );
    }

    /// 带本地图片导出：图片要真的嵌进 PDF（体积明显大于纯文字版）。
    #[test]
    #[ignore]
    fn exports_pdf_with_local_image() {
        let dir = std::env::temp_dir().join("cpui-md-export-img");
        std::fs::create_dir_all(&dir).unwrap();
        let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        let icon = ["icon-256.png", "icon-1024.png"]
            .iter()
            .map(|name| icon.join(name))
            .find(|path| path.exists())
            .expect("仓库里应当有图标 png 可用");
        std::fs::copy(&icon, dir.join("pic.png")).unwrap();

        let target = dir.join("图片.pdf");
        export_pdf("# 图片\n\n![图标](pic.png)\n", "图片", Some(&dir), &target).expect("导出应当成功");
        let bytes = std::fs::read(&target).expect("PDF 应当存在");
        assert!(bytes.starts_with(b"%PDF"));
        assert!(bytes.len() > 10_000, "带图 PDF 只有 {} 字节，图片大概没进去", bytes.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 公式导出：MathML 要真的进 HTML，并且能打出 PDF。
    #[test]
    #[ignore]
    fn exports_pdf_with_math() {
        let dir = std::env::temp_dir().join("cpui-md-export-math");
        std::fs::create_dir_all(&dir).unwrap();
        let source = "# 公式\n\n行内 $E = mc^2$ 与分式 $\\frac{a+b}{2}$。\n\n\
                      $$\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}$$\n\n\
                      $$\\ce{2H2 + O2 -> 2H2O}$$\n\n$$\\sqrt{x^2+y^2} \\quad \\int_0^\\infty e^{-x^2}dx$$\n";
        let html = to_html(source, "公式", None);
        assert!(html.contains("<math>"), "公式没进 HTML：{html}");
        assert!(html.contains("<mfrac>"), "分式没进 MathML");

        let target = dir.join("公式.pdf");
        export_pdf(source, "公式", None, &target).expect("导出应当成功");
        let bytes = std::fs::read(&target).expect("PDF 应当存在");
        assert!(bytes.starts_with(b"%PDF"));
        assert!(bytes.len() > 1000);
    }

    /// 用仓库里的示例文档 `examples/formulas.md` 真导一次 PDF（默认跳过）。
    #[test]
    #[ignore]
    fn exports_example_doc_pdf() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let base = root.join("examples");
        let source = std::fs::read_to_string(base.join("formulas.md")).expect("示例文档应当存在");
        let html = to_html(&source, "公式与特殊符号示例", Some(&base));
        assert!(html.contains("<math>"), "示例里的公式没进 HTML");
        let target = base.join("formulas.pdf");
        export_pdf(&source, "公式与特殊符号示例", Some(&base), &target).expect("导出应当成功");
        let bytes = std::fs::read(&target).expect("PDF 应当存在");
        assert!(bytes.starts_with(b"%PDF"));
        println!("{} ({} 字节)", target.display(), bytes.len());
    }

    /// 把生成的 HTML 落到临时目录，方便肉眼比对（默认跳过）。
    #[test]
    #[ignore]
    fn dumps_html_for_inspection() {
        let path = std::env::temp_dir().join("md-export-sample.html");
        let source = "# 渲染验收\n\n中文段落 **加粗** 与 `代码`。\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n";
        std::fs::write(&path, to_html(source, "渲染验收", None)).unwrap();
        println!("{}", path.display());
    }

    /// 真跑一遍浏览器打印，验证整条链路（默认跳过：`cargo test -- --ignored`）。
    #[test]
    #[ignore]
    fn exports_a_real_pdf() {        let target = std::env::temp_dir().join("cpui-md-export/测试.pdf");
        let source = "# 标题\n\n中文段落 **加粗**。\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n\
                      - [x] 完成\n- [ ] 待办\n\n```rust\nfn main() {}\n```\n";
        export_pdf(source, "测试文档", None, &target).expect("导出应当成功");
        let bytes = std::fs::read(&target).expect("PDF 应当存在");
        assert!(bytes.starts_with(b"%PDF"), "应当是 PDF 文件");
        assert!(bytes.len() > 1000);
        let _ = std::fs::remove_file(&target);
    }
}
