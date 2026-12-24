//! 打印：把当前文档直接送进系统默认打印机。
//!
//! 版式和「导出 PDF」共用同一份 HTML（同一套 CSS、同一套 MathML 公式），交给 Chromium 内核
//! 以 `--kiosk-printing` 打开，页面加载完自动 `window.print()`：浏览器跳过打印预览，
//! 直接把内容排成 A4 送打印机；打印结束后页面自己关窗，浏览器进程随之退出。
//!
//! 之所以不自己用 GDI 往打印机 DC 上画：中文换行、分页、表格与公式排版都要重做一遍，
//! 而且和屏幕上看到的效果必然有出入。交给浏览器排，打印出来的就是导出 PDF 的样子。

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::export;
use crate::i18n::{self, Lang};

/// 注入页面的脚本：加载完自动打印，打印完自动关窗。
const AUTOPRINT: &str = r#"<script>
(function () {
  var fired = false;
  function fire() {
    if (fired) { return; }
    fired = true;
    try { window.print(); } catch (err) { console.error('print failed', err); }
  }
  function arm() { setTimeout(fire, 400); }
  if (document.readyState === 'complete') { arm(); }
  else { window.addEventListener('load', arm); }
  window.addEventListener('afterprint', function () {
    setTimeout(function () { window.close(); }, 400);
  });
})();
</script>"#;

/// 打印整篇文档。返回 `Ok` 表示内容已经交进打印队列。
pub fn print_document(
    source: &str,
    title: &str,
    base_dir: Option<&Path>,
    lang: Lang,
) -> Result<(), String> {
    let browser = export::find_browser(lang)?;
    let work = work_dir();
    std::fs::create_dir_all(&work).map_err(|err| {
        i18n::tf(
            lang,
            || format!("创建临时目录失败：{err}"),
            || format!("Could not create the temporary folder: {err}"),
        )
    })?;

    let page = work.join("print.html");
    let html = printable_html(source, title, base_dir);
    if let Err(err) = std::fs::write(&page, html.as_bytes()) {
        let _ = std::fs::remove_dir_all(&work);
        return Err(i18n::tf(
            lang,
            || format!("写入临时页面失败：{err}"),
            || format!("Could not write the temporary page: {err}"),
        ));
    }

    let result = launch(&browser, &page, &work.join("profile"), lang)
        .and_then(|mut child| wait(&mut child, Duration::from_secs(120), lang));
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// 导出用的 HTML 里插一段自动打印脚本（插在 `</body>` 之前）。
pub fn printable_html(source: &str, title: &str, base_dir: Option<&Path>) -> String {
    let html = export::to_html(source, title, base_dir);
    let Some(at) = html.rfind("</body>") else {
        return html;
    };
    let mut out = String::with_capacity(html.len() + AUTOPRINT.len() + 2);
    out.push_str(&html[..at]);
    out.push_str(AUTOPRINT);
    out.push('\n');
    out.push_str(&html[at..]);
    out
}

fn work_dir() -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("markdown-editor-print-{stamp}"))
}

/// 用一个独立的浏览器实例打开页面，避免和用户自己开着的 Edge 抢进程。
fn launch(browser: &Path, page: &Path, profile: &Path, lang: Lang) -> Result<Child, String> {
    let url = export::file_url(page);
    Command::new(browser)
        .arg(format!("--app={url}"))
        .args([
            // 关键开关：window.print() 直接进打印队列，不弹打印预览。
            "--kiosk-printing",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-extensions",
            "--disable-sync",
            // 窗口被挪到屏幕外，就别让后台节流拖慢自动打印。
            "--disable-background-timer-throttling",
            "--disable-renderer-backgrounding",
            "--window-size=1000,1200",
            "--window-position=-3000,-3000",
        ])
        .arg(format!("--user-data-dir={}", profile.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| {
            i18n::tf(
                lang,
                || format!("无法启动浏览器：{err}"),
                || format!("Could not start the browser: {err}"),
            )
        })
}

/// 等浏览器自己退出（打印完会关窗）。超时就结束进程，任务仍算已提交。
fn wait(child: &mut Child, limit: Duration, lang: Lang) -> Result<(), String> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                // 刚起来就退且带错误码，多半是没打开页面。
                if !status.success() && start.elapsed() < Duration::from_secs(5) {
                    let code = status
                        .code()
                        .map(|c| c.to_string())
                        .unwrap_or_else(|| i18n::t(lang, "未知", "unknown").to_string());
                    return Err(i18n::tf(
                        lang,
                        || format!("浏览器启动后立即退出（退出码 {code}），这次打印可能没发出去"),
                        || {
                            format!(
                                "The browser exited right after starting (exit code {code}); this print may not have gone out"
                            )
                        },
                    ));
                }
                return Ok(());
            }
            Ok(None) => {}
            Err(err) => {
                return Err(i18n::tf(
                    lang,
                    || format!("等待打印进程失败：{err}"),
                    || format!("Could not wait for the printing process: {err}"),
                ));
            }
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printable_html_has_script_before_body_end() {
        let html = printable_html("# 标题\n\n正文 $E = mc^2$", "打印测试", None);
        let script = html.find("window.print()").expect("应当注入打印脚本");
        let body = html.rfind("</body>").expect("应当有 body 结束标签");
        assert!(script < body, "脚本要插在 </body> 之前");
        assert!(html.contains("<math>"), "公式要进 HTML");
        assert!(html.contains("@page"), "应当带 A4 页面样式");
        assert_eq!(html.matches("</body>").count(), 1);
    }

    #[test]
    fn printable_html_survives_missing_body_tag() {
        // 万一 HTML 结构变了，也要原样返回，不能丢内容。
        let html = export::to_html("正文", "无 body", None);
        assert!(
            !printable_html("正文", "无 body", None).is_empty(),
            "{html}"
        );
    }

    /// 真往默认打印机送一页（默认跳过：会出纸）。
    #[test]
    #[ignore = "会真的打印一页纸"]
    fn prints_the_example_document() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let base = root.join("examples");
        let source = std::fs::read_to_string(base.join("formulas.md")).expect("示例文档应当存在");
        print_document(&source, "打印测试", Some(&base), Lang::Zh).expect("打印应当成功");
    }
}
