//! 导出 PDF：把 Markdown 转成带样式的 HTML，交给系统中的 Chromium 内核（Edge / Chrome）
//! 以无头模式打印成 PDF。
//!
//! 之所以不用 PDF 库自己排版：中文要嵌字体、还要处理换行与分页，交给浏览器既省事，
//! 排版质量也更好，而且 Windows 自带 Edge，不额外依赖网络。

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::i18n::{self, Lang};

/// 一次导出最多等多久。带一堆本地截图的文档本机实测二十多秒，
/// 留足余量；真卡住就杀掉浏览器报错，而不是让按钮永远停在「导出中」。
const EXPORT_TIMEOUT: Duration = Duration::from_secs(180);

/// 目标 PDF 的默认位置：与 Markdown 同目录、同名的 `.pdf`。
pub fn suggested_path(document: &Path) -> PathBuf {
    document.with_extension("pdf")
}

/// 导出时先写这个文件，成功后再改名过去：
/// 中途失败（浏览器崩了、超时、磁盘满）不会把上一次导出的 PDF 毁掉。
/// 结尾故意还是 `.pdf`，免得浏览器因为扩展名不认识就不写。
fn staging_path(target: &Path) -> PathBuf {
    let stem = target
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".to_string());
    target.with_file_name(format!("{stem}.exporting.pdf"))
}

/// 浏览器用户目录，复用可以让第二次导出快很多。
fn profile_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("markdown-editor").join("browser-profile")
}

/// 诊断日志：每次尝试的退出码、耗时、产物大小与 stderr 都记一行。
/// 导出失败时弹窗会把这个路径给出来，用户可以直接发过来，不用靠猜。
pub fn log_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("markdown-editor").join("export.log")
}

fn log_line(line: &str) {
    use std::io::Write;
    let path = log_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let _ = writeln!(file, "[{stamp}] {line}");
    }
}

/// 等浏览器把 PDF 真正写完再判断成败。
///
/// Chromium 的 `--print-to-pdf` 是异步写盘：主进程经常在文件落盘之前就以退出码 0
/// 结束（页面越大、本地图片越多越明显）。退出后立刻读文件会读到「不存在」，
/// 于是每一次尝试都被判成失败，弹窗写「退出码 0，浏览器没给出原因」——
/// 而实际上文件一两秒后就写好了，只是留在了 `.exporting.pdf` 上没人认领。
/// 这里按体积稳定来判断：连续两次读到的体积相同且像样，就算写完。
fn wait_for_pdf(path: &Path, limit: Duration) -> u64 {
    let start = Instant::now();
    let mut last = 0u64;
    let mut stable = 0u32;
    loop {
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if size > 400 && size == last {
            stable += 1;
            if stable >= 2 {
                return size;
            }
        } else {
            last = size;
            stable = 0;
        }
        if start.elapsed() >= limit {
            return size;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// 把临时文件改成正式文件名。Windows 上浏览器子进程可能还握着句柄，失败就再试几次。
fn rename_when_free(staging: &Path, target: &Path) -> std::io::Result<()> {
    let mut last = None;
    for attempt in 0..6 {
        match std::fs::rename(staging, target) {
            Ok(()) => return Ok(()),
            Err(err) => {
                last = Some(err);
                if attempt < 5 {
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("rename failed")))
}

/// 结束一次浏览器调用，连它的子进程一起收掉。
///
/// 只 `kill` 直接子进程是不够的：Chromium 的 renderer / utility 进程会留下来
/// 继续占着 user-data-dir，下一次导出启动的浏览器发现「已有实例」，会立刻以
/// 退出码 0 退场、什么文件都不写 —— 表现就是「都导出失败，浏览器没给出原因」。
fn kill_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        let pid = child.id().to_string();
        let _ = Command::new("taskkill")
            .args(["/PID", &pid, "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// 一次浏览器调用的结果，失败时用来解释「为什么没出 PDF」。
struct Outcome {
    code: Option<i32>,
    stderr: String,
    elapsed: Duration,
}

impl Outcome {
    fn describe(&self, lang: Lang) -> String {
        let code = self
            .code
            .map(|code| code.to_string())
            .unwrap_or_else(|| i18n::t(lang, "未知", "unknown").to_string());
        // 浏览器的 stderr 里噪音很多（QQBrowser 探测、cookie 之类），挑第一条像原因的。
        let reason = self
            .stderr
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .find(|line| {
                line.contains("ERROR")
                    || line.contains("Error")
                    || line.contains("error")
                    || line.contains("Failed")
                    || line.contains("failed")
            })
            .unwrap_or_else(|| {
                if self.elapsed < Duration::from_millis(1500) {
                    i18n::t(
                        lang,
                        "浏览器秒退，多半是被已在运行的 Edge / 残留进程接管了",
                        "the browser quit immediately, most likely taken over by a running Edge or a leftover process",
                    )
                } else {
                    i18n::t(lang, "浏览器没给出原因", "the browser gave no reason")
                }
            });
        i18n::tf(
            lang,
            || format!("退出码 {code}，耗时 {:.1} 秒，{reason}", self.elapsed.as_secs_f32()),
            || {
                format!(
                    "exit code {code}, took {:.1}s, {reason}",
                    self.elapsed.as_secs_f32()
                )
            },
        )
    }
}

/// 导出一份 PDF。`base_dir` 用来把相对路径的图片解析成绝对路径。
pub fn export_pdf(
    source: &str,
    title: &str,
    base_dir: Option<&Path>,
    target: &Path,
    lang: Lang,
) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| {
                i18n::tf(
                    lang,
                    || format!("创建目录失败：{err}"),
                    || format!("Could not create the folder: {err}"),
                )
            })?;
        }
    }

    let browser = find_browser(lang)?;
    let html = to_html(source, title, base_dir);

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let work = std::env::temp_dir().join(format!("markdown-editor-{stamp}"));
    std::fs::create_dir_all(&work).map_err(|err| {
        i18n::tf(
            lang,
            || format!("创建临时目录失败：{err}"),
            || format!("Could not create the temporary folder: {err}"),
        )
    })?;
    let page = work.join("document.html");
    std::fs::write(&page, html.as_bytes()).map_err(|err| {
        i18n::tf(
            lang,
            || format!("写入临时 HTML 失败：{err}"),
            || format!("Could not write the temporary HTML: {err}"),
        )
    })?;

    let staging = staging_path(target);
    let _ = std::fs::remove_file(&staging);

    let url = file_url(&page);
    let pdf_arg = format!("--print-to-pdf={}", staging.display());

    // 三套配置挨个试：先复用固定 profile（快），再退到两套一次性 profile（干净）。
    // 固定 profile 一旦被上一次的浏览器进程留下锁、或者里面的配置坏了，
    // 无头浏览器会一声不响地退出、什么都不写，这就是「都导出失败」的典型来源。
    // 两套一次性目录是为了防「上一次的残留进程还占着目录」—— 每套都用新路径。
    let profiles = [
        (
            i18n::t(lang, "复用配置", "reused profile").to_string(),
            profile_dir(),
        ),
        (
            i18n::t(lang, "独立配置 1", "clean profile 1").to_string(),
            work.join("profile-1"),
        ),
        (
            i18n::t(lang, "独立配置 2", "clean profile 2").to_string(),
            work.join("profile-2"),
        ),
    ];

    let mut failures: Vec<String> = Vec::new();
    let mut attempts = 0usize;
    for (label, profile) in profiles {
        let _ = std::fs::create_dir_all(&profile);
        for headless in ["--headless=new", "--headless"] {
            attempts += 1;
            if attempts > 1 {
                // 上一次即使退出码是 0，子进程也可能还在收尾；立刻再起一个会撞上
                // 同一个单例，于是「秒退 + 不产文件」。给它一点时间退干净。
                std::thread::sleep(Duration::from_millis(400));
            }
            let _ = std::fs::remove_file(&staging);
            let mut command = Command::new(&browser);
            command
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
                .arg(&url);

            match run_browser(&mut command, EXPORT_TIMEOUT, lang) {
                Ok(outcome) => {
                    // 浏览器退出不代表文件写完：给它一点时间落盘再判成败。
                    let produced = wait_for_pdf(&staging, Duration::from_secs(8));
                    log_line(&format!(
                        "attempt {} {} ({}) code={:?} elapsed={:.2}s produced={} stderr={}",
                        attempts,
                        headless,
                        label,
                        outcome.code,
                        outcome.elapsed.as_secs_f32(),
                        produced,
                        outcome
                            .stderr
                            .lines()
                            .map(str::trim)
                            .filter(|line| !line.is_empty())
                            .take(6)
                            .collect::<Vec<_>>()
                            .join(" / ")
                    ));
                    if produced > 400 {
                        log_line(&format!("ok {headless} ({label}) {produced} bytes"));
                        // 成功才动真正的目标文件。
                        if let Err(err) = rename_when_free(&staging, target) {
                            let _ = std::fs::remove_file(&staging);
                            let _ = std::fs::remove_dir_all(&work);
                            let name = target
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| target.display().to_string());
                            return Err(i18n::tf(
                                lang,
                                || {
                                    format!(
                                        "写不进 {name}：{err}。若这份 PDF 正在阅读器里打开，先关掉再导出"
                                    )
                                },
                                || {
                                    format!(
                                        "Could not write {name}: {err}. If the PDF is open in a viewer, close it and export again"
                                    )
                                },
                            ));
                        }
                        let _ = std::fs::remove_dir_all(&work);
                        return Ok(());
                    }
                    failures.push(i18n::tf(
                        lang,
                        || format!("{headless}（{label}）：{}", outcome.describe(lang)),
                        || format!("{headless} ({label}): {}", outcome.describe(lang)),
                    ));
                }
                Err(err) => {
                    log_line(&format!(
                        "attempt {attempts} {headless} ({label}) failed: {err}"
                    ));
                    failures.push(i18n::tf(
                        lang,
                        || format!("{headless}（{label}）：{err}"),
                        || format!("{headless} ({label}): {err}"),
                    ))
                }
            }
        }
    }

    let _ = std::fs::remove_file(&staging);
    let _ = std::fs::remove_dir_all(&work);
    let log = log_path().display().to_string();
    Err(i18n::tf(
        lang,
        || {
            format!(
                "浏览器没有生成 PDF（试了 {} 次）：\n{}\n\n若 Edge 正开着，或上一次导出还没退干净，先关掉再试；\
也可以把环境变量 MARKDOWN_EDITOR_BROWSER 指向 Chrome。每次尝试的明细已记到：{log}",
                failures.len(),
                failures.join("\n")
            )
        },
        || {
            format!(
                "The browser did not produce a PDF ({} attempts):\n{}\n\nIf Edge is running, or the previous export never exited, close it and try again; \
you can also point MARKDOWN_EDITOR_BROWSER at Chrome. Attempt details were written to: {log}",
                failures.len(),
                failures.join("\n")
            )
        },
    ))
}

/// 跑一次浏览器并等它结束，超时就杀掉。
fn run_browser(command: &mut Command, limit: Duration, lang: Lang) -> Result<Outcome, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            i18n::tf(
                lang,
                || format!("无法启动浏览器：{err}"),
                || format!("Could not start the browser: {err}"),
            )
        })?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stderr = String::new();
                if let Some(mut pipe) = child.stderr.take() {
                    let _ = pipe.read_to_string(&mut stderr);
                }
                return Ok(Outcome {
                    code: status.code(),
                    stderr,
                    elapsed: start.elapsed(),
                });
            }
            Ok(None) => {}
            Err(err) => {
                return Err(i18n::tf(
                    lang,
                    || format!("等待浏览器失败：{err}"),
                    || format!("Could not wait for the browser: {err}"),
                ));
            }
        }
        if start.elapsed() > limit {
            kill_tree(&mut child);
            return Err(i18n::tf(
                lang,
                || format!("超过 {} 秒还没跑完，已结束浏览器", limit.as_secs()),
                || {
                    format!(
                        "It did not finish within {} seconds, so the browser was stopped",
                        limit.as_secs()
                    )
                },
            ));
        }
        std::thread::sleep(Duration::from_millis(150));
    }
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
pub(crate) fn find_browser(lang: Lang) -> Result<PathBuf, String> {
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
        .ok_or_else(|| {
            i18n::t(
                lang,
                "没找到 Edge 或 Chrome，无法打印 PDF",
                "No Edge or Chrome found, so a PDF cannot be printed",
            )
            .to_string()
        })
}

/// 组装自带样式的 HTML 文档。
pub(crate) fn to_html(source: &str, title: &str, base_dir: Option<&Path>) -> String {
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
            // pulldown-cmark 输出 HTML 时会把链接目标做 URL 编码（中文变 %E5%85%A5），
            // 直接拿去 join 就成了 %25E5 这种二次编码的死路径：预览侧解过码所以有图，
            // 导出的 PDF 只剩破图。两边必须用同一套解码。
            let decoded = crate::images::percent_decode(value);
            out.push_str(&file_url(&base_dir.join(decoded)));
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
pub(crate) fn file_url(path: &Path) -> String {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut slashed = absolute.to_string_lossy().replace('\\', "/");
    if !slashed.starts_with('/') {
        slashed.insert(0, '/');
    }
    let mut url = String::from("file://");
    for byte in slashed.bytes() {
        let keep =
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'/' | b':');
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

    /// 浏览器退出后文件才落盘的情况：不能一读不到就判失败。
    #[test]
    fn waits_for_late_pdf_file() {
        let dir = std::env::temp_dir().join(format!("md-waitpdf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建临时目录");
        let path = dir.join("late.pdf");

        std::thread::spawn({
            let path = path.clone();
            move || {
                std::thread::sleep(Duration::from_millis(600));
                let _ = std::fs::write(&path, vec![b'x'; 2_000]);
            }
        });

        let size = wait_for_pdf(&path, Duration::from_secs(5));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(size >= 2_000, "要等到延迟落盘的 PDF，实际只读到 {size} 字节");
    }

    /// 中文文件名：`pulldown-cmark` 输出 HTML 时先把链接编码成 `%E5%85%A5`，
    /// 导出侧必须解码回真实路径再编码一次，否则拼出 `%25E5` 死路径 ——
    /// 表现就是「右栏预览有图、导出的 PDF 里全是破图」。
    #[test]
    fn chinese_image_names_are_encoded_once() {
        let dir = Path::new(r"D:\notes");
        let html = to_html("![入场](images/01-入场流程画布.png)", "t", Some(dir));

        assert!(
            html.contains("images/01-%E5%85%A5%E5%9C%BA%E6%B5%81%E7%A8%8B%E7%94%BB%E5%B8%83.png"),
            "中文文件名应当只编码一次：{html}"
        );
        assert!(!html.contains("%25E5"), "不能二次编码：{html}");
    }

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
    fn remote_images_are_left_alone() {
        let html = resolve_images("<img src=\"https://x/y.png\">", Path::new("C:/docs"));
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
        export_pdf(
            "# 图片\n\n![图标](pic.png)\n",
            "图片",
            Some(&dir),
            &target,
            Lang::Zh,
        )
        .expect("导出应当成功");
        let bytes = std::fs::read(&target).expect("PDF 应当存在");
        assert!(bytes.starts_with(b"%PDF"));
        assert!(
            bytes.len() > 10_000,
            "带图 PDF 只有 {} 字节，图片大概没进去",
            bytes.len()
        );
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
        export_pdf(source, "公式", None, &target, Lang::Zh).expect("导出应当成功");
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
        export_pdf(
            &source,
            "公式与特殊符号示例",
            Some(&base),
            &target,
            Lang::Zh,
        )
        .expect("导出应当成功");
        let bytes = std::fs::read(&target).expect("PDF 应当存在");
        assert!(bytes.starts_with(b"%PDF"));
        println!("{} ({} 字节)", target.display(), bytes.len());
    }

    /// 把生成的 HTML 落到临时目录，方便肉眼比对（默认跳过）。
    #[test]
    #[ignore]
    fn dumps_html_for_inspection() {
        let path = std::env::temp_dir().join("md-export-sample.html");
        let source =
            "# 渲染验收\n\n中文段落 **加粗** 与 `代码`。\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n";
        std::fs::write(&path, to_html(source, "渲染验收", None)).unwrap();
        println!("{}", path.display());
    }

    /// 真跑一遍浏览器打印，验证整条链路（默认跳过：`cargo test -- --ignored`）。
    #[test]
    #[ignore]
    fn exports_a_real_pdf() {
        let target = std::env::temp_dir().join("cpui-md-export/测试.pdf");
        let source = "# 标题\n\n中文段落 **加粗**。\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n\
                      - [x] 完成\n- [ ] 待办\n\n```rust\nfn main() {}\n```\n";
        export_pdf(source, "测试文档", None, &target, Lang::Zh).expect("导出应当成功");
        let bytes = std::fs::read(&target).expect("PDF 应当存在");
        assert!(bytes.starts_with(b"%PDF"), "应当是 PDF 文件");
        assert!(bytes.len() > 1000);
        let _ = std::fs::remove_file(&target);
    }
}
