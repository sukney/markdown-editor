//! 打印预览：把导出的 PDF 逐页渲染成位图，界面上当作纸面显示。
//!
//! 用系统自带的 `Windows.Data.Pdf`（WinRT）渲染，不额外打包 PDF 引擎：导出的 PDF 就是最终
//! 纸面，所以预览看到的分页、页边距、公式与真打出来的完全一样。

use std::path::Path;

use cpui::Bitmap;

#[cfg(not(windows))]
use crate::i18n;
use crate::i18n::Lang;

/// 一次预览的结果：每页一张位图，加上单页尺寸（PDF 点，96 dpi 下的像素）。
pub struct Pages {
    pub pages: Vec<Bitmap>,
    pub size: (f32, f32),
}

/// 预览最多渲染多少页：超长文档先看前若干页，不必为一个预览等几十秒、吃几百兆内存。
pub const MAX_PAGES: usize = 20;

#[cfg(windows)]
mod imp {
    use std::path::Path;
    use std::time::Duration;

    use cpui::Bitmap;
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::core::{HSTRING, RuntimeType};
    use windows_future::{AsyncStatus, IAsyncAction, IAsyncOperation};

    use super::{MAX_PAGES, Pages};
    use crate::i18n::{self, Lang};

    /// 等一个异步操作完成。WinRT 没有回调也能轮询状态，比引一个执行器省事。
    fn wait_op<T: RuntimeType>(op: &IAsyncOperation<T>, lang: Lang) -> Result<T, String> {
        loop {
            match op.Status().map_err(|err| err.to_string())? {
                AsyncStatus::Started => std::thread::sleep(Duration::from_millis(4)),
                AsyncStatus::Completed => return op.GetResults().map_err(|err| err.to_string()),
                AsyncStatus::Canceled => {
                    return Err(i18n::t(lang, "渲染被取消", "Rendering was cancelled").to_string());
                }
                AsyncStatus::Error => {
                    let code = format!("{:?}", op.ErrorCode());
                    return Err(i18n::tf(
                        lang,
                        || format!("渲染失败：{code}"),
                        || format!("Rendering failed: {code}"),
                    ));
                }
                _ => {
                    return Err(i18n::t(
                        lang,
                        "渲染状态异常",
                        "The renderer reported an unexpected state",
                    )
                    .to_string());
                }
            }
        }
    }

    fn wait_action(action: &IAsyncAction, lang: Lang) -> Result<(), String> {
        loop {
            match action.Status().map_err(|err| err.to_string())? {
                AsyncStatus::Started => std::thread::sleep(Duration::from_millis(4)),
                AsyncStatus::Completed => return Ok(()),
                AsyncStatus::Canceled => {
                    return Err(i18n::t(lang, "渲染被取消", "Rendering was cancelled").to_string());
                }
                AsyncStatus::Error => {
                    let code = format!("{:?}", action.ErrorCode());
                    return Err(i18n::tf(
                        lang,
                        || format!("渲染失败：{code}"),
                        || format!("Rendering failed: {code}"),
                    ));
                }
                _ => {
                    return Err(i18n::t(
                        lang,
                        "渲染状态异常",
                        "The renderer reported an unexpected state",
                    )
                    .to_string());
                }
            }
        }
    }

    /// 把 PDF 的每一页渲染成 PNG 再解码成 `Bitmap`。
    /// `progress` 每渲染完一页回调一次 (已完成页数, 总页数)，用来在界面上显示进度。
    pub fn render(
        pdf: &Path,
        progress: &mut dyn FnMut(usize, usize),
        lang: Lang,
    ) -> Result<Pages, String> {
        // SAFETY: WinRT 调用前先把这个线程放进 MTA 公寓；重复初始化只是返回 S_FALSE。
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }

        // WinRT 只认绝对路径。
        let path = std::path::absolute(pdf).map_err(|err| {
            i18n::tf(
                lang,
                || format!("路径解析失败：{err}"),
                || format!("Could not resolve the path: {err}"),
            )
        })?;
        let path = path.display().to_string();

        let file = wait_op(
            &StorageFile::GetFileFromPathAsync(&HSTRING::from(path))
                .map_err(|err| err.to_string())?,
            lang,
        )?;
        let document = wait_op(
            &PdfDocument::LoadFromFileAsync(&file).map_err(|err| err.to_string())?,
            lang,
        )?;
        let count = document.PageCount().map_err(|err| err.to_string())? as usize;
        if count == 0 {
            return Err(i18n::t(lang, "PDF 里没有页面", "The PDF has no pages").to_string());
        }

        let first = document.GetPage(0).map_err(|err| err.to_string())?;
        let size = first.Size().map_err(|err| err.to_string())?;
        let size = (size.Width, size.Height);

        // 渲染宽度：默认 96 dpi 的页面在 125% 缩放下会发虚，抬到 1100 像素宽再交给界面缩小。
        // 一页 1100 宽的 RGBA 约 6.7 MB，页数也要按这个量掐着来。
        let options = PdfPageRenderOptions::new().map_err(|err| err.to_string())?;
        let target_width = 1100.0_f32.min(size.0 * 2.0).max(size.0);
        options
            .SetDestinationWidth(target_width as u32)
            .map_err(|err| err.to_string())?;

        let mut pages = Vec::with_capacity(count.min(MAX_PAGES));
        let total = count.min(MAX_PAGES);
        progress(0, total);
        for index in 0..total {
            let page = document
                .GetPage(index as u32)
                .map_err(|err| err.to_string())?;
            let stream = InMemoryRandomAccessStream::new().map_err(|err| err.to_string())?;
            let action = page
                .RenderWithOptionsToStreamAsync(&stream, &options)
                .map_err(|err| err.to_string())?;
            wait_action(&action, lang)?;

            let len = stream.Size().map_err(|err| err.to_string())?;
            stream.Seek(0).map_err(|err| err.to_string())?;
            let input = stream.GetInputStreamAt(0).map_err(|err| err.to_string())?;
            let reader = DataReader::CreateDataReader(&input).map_err(|err| err.to_string())?;
            wait_op(
                &reader
                    .LoadAsync(len as u32)
                    .map_err(|err| err.to_string())?,
                lang,
            )?;
            let mut bytes = vec![0u8; len as usize];
            reader
                .ReadBytes(&mut bytes)
                .map_err(|err| err.to_string())?;

            let bitmap = Bitmap::from_png(&bytes).map_err(|err| {
                i18n::tf(
                    lang,
                    || format!("PDF 第 {} 页解码失败：{err}", index + 1),
                    || format!("Could not decode page {} of the PDF: {err}", index + 1),
                )
            })?;
            pages.push(bitmap);
            progress(index + 1, total);
        }

        Ok(Pages { pages, size })
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::Path;

    use super::Pages;

    pub fn render(
        _pdf: &Path,
        _progress: &mut dyn FnMut(usize, usize),
        lang: Lang,
    ) -> Result<Pages, String> {
        Err(i18n::t(
            lang,
            "打印预览目前只在 Windows 上实现",
            "The print preview is only implemented on Windows",
        )
        .to_string())
    }
}

/// 把 PDF 渲染成逐页位图。调用方应放在后台线程。
#[cfg_attr(not(test), allow(dead_code))]
pub fn render_pages(pdf: &Path) -> Result<Pages, String> {
    render_pages_with(pdf, |_, _| {}, Lang::Zh)
}

/// 同上，另外把渲染进度回调出去：`(已渲染页数, 总页数)`。
pub fn render_pages_with(
    pdf: &Path,
    mut progress: impl FnMut(usize, usize),
    lang: Lang,
) -> Result<Pages, String> {
    imp::render(pdf, &mut progress, lang)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真渲染一份导出好的 PDF（默认跳过：要跑浏览器 + WinRT）。
    #[test]
    #[ignore]
    fn renders_example_pdf_pages() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let pdf = root.join("examples/formulas.pdf");
        if !pdf.exists() {
            eprintln!("没有 {}，先跑 exports_example_doc_pdf", pdf.display());
            return;
        }
        let pages = render_pages(&pdf).expect("渲染应当成功");
        assert_eq!(pages.pages.len(), 2, "示例文档是 2 页");
        let (width, height) = pages.pages[0].size();
        assert!(width >= 700, "渲染宽度太小：{width}");
        assert!(height > width, "A4 应当是纵向：{width}x{height}");
        assert!(pages.size.1 > pages.size.0, "页面尺寸也应当是纵向");
    }

    /// 进度回调必须从 0/总页数 一路报到 总页数/总页数，每页一次。
    #[test]
    #[ignore]
    fn progress_reports_every_page() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let pdf = root.join("examples/formulas.pdf");
        if !pdf.exists() {
            eprintln!("没有 {}，先跑 exports_example_doc_pdf", pdf.display());
            return;
        }
        let mut seen = Vec::new();
        let pages = render_pages_with(
            &pdf,
            |done, total| {
                println!("progress {done}/{total}");
                seen.push((done, total));
            },
            Lang::Zh,
        )
        .expect("渲染应当成功");
        assert_eq!(seen.first(), Some(&(0, pages.pages.len())), "先从 0 页开始");
        assert_eq!(
            seen.last(),
            Some(&(pages.pages.len(), pages.pages.len())),
            "最后一页要报到满"
        );
        assert_eq!(
            seen.len(),
            pages.pages.len() + 1,
            "每渲染完一页回调一次：{seen:?}"
        );
    }
}
