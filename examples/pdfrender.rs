//! 试验：用系统自带的 Windows.Data.Pdf 把 PDF 第 1 页渲染成 PNG。
//!
//! 打印预览打算复用这条路：导出的 PDF 就是最终纸面，逐页渲染成位图给界面显示，
//! 预览看到的分页与真正打印出来的一致。
//!
//! 跑法：`cargo run --example pdfrender -- examples/formulas.pdf`

#[cfg(windows)]
fn main() -> Result<(), String> {
    use std::time::Duration;

    use windows::Data::Pdf::PdfDocument;
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::core::HSTRING;
    use windows_future::{AsyncStatus, IAsyncAction, IAsyncOperation};

    fn wait_op<T: windows::core::RuntimeType>(op: &IAsyncOperation<T>) -> Result<T, String> {
        loop {
            match op.Status().map_err(|e| e.to_string())? {
                AsyncStatus::Started => std::thread::sleep(Duration::from_millis(5)),
                AsyncStatus::Completed => return op.GetResults().map_err(|e| e.to_string()),
                AsyncStatus::Canceled => return Err("操作被取消".to_string()),
                AsyncStatus::Error => {
                    return Err(format!("异步操作失败：{:?}", op.ErrorCode()));
                }
                _ => return Err("异步操作状态异常".to_string()),
            }
        }
    }

    fn wait_action(action: &IAsyncAction) -> Result<(), String> {
        loop {
            match action.Status().map_err(|e| e.to_string())? {
                AsyncStatus::Started => std::thread::sleep(Duration::from_millis(5)),
                AsyncStatus::Completed => return Ok(()),
                AsyncStatus::Canceled => return Err("操作被取消".to_string()),
                AsyncStatus::Error => {
                    return Err(format!("异步操作失败：{:?}", action.ErrorCode()));
                }
                _ => return Err("异步操作状态异常".to_string()),
            }
        }
    }

    // SAFETY: 后台线程首次调用 WinRT 前初始化 MTA 公寓。
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }

    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "examples/formulas.pdf".to_string());
    // WinRT 只认绝对路径，相对路径会返回 HRESULT 0x800700A1。
    let path = std::path::absolute(&path)
        .map_err(|e| format!("路径解析失败：{e}"))?
        .display()
        .to_string();
    let started = std::time::Instant::now();

    let file = wait_op(
        &unsafe { StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_str())) }
            .map_err(|e| e.to_string())?,
    )?;
    let doc =
        wait_op(&unsafe { PdfDocument::LoadFromFileAsync(&file) }.map_err(|e| e.to_string())?)?;
    let pages = unsafe { doc.PageCount() }.map_err(|e| e.to_string())?;
    println!("页数：{pages}");

    let page = unsafe { doc.GetPage(0) }.map_err(|e| e.to_string())?;
    let size = unsafe { page.Size() }.map_err(|e| e.to_string())?;
    println!("首页尺寸：{:.1} x {:.1}", size.Width, size.Height);

    let stream = InMemoryRandomAccessStream::new().map_err(|e| e.to_string())?;
    let action = unsafe { page.RenderToStreamAsync(&stream) }.map_err(|e| e.to_string())?;
    wait_action(&action)?;

    let len = unsafe { stream.Size() }.map_err(|e| e.to_string())?;
    unsafe { stream.Seek(0) }.map_err(|e| e.to_string())?;
    let reader = DataReader::CreateDataReader(
        &unsafe { stream.GetInputStreamAt(0) }.map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    wait_op(&unsafe { reader.LoadAsync(len as u32) }.map_err(|e| e.to_string())?)?;
    let mut bytes = vec![0u8; len as usize];
    // SAFETY: buffer 长度就是刚读到的字节数。
    unsafe { reader.ReadBytes(&mut bytes) };

    let out = std::env::temp_dir().join("pdfrender-page1.png");
    std::fs::write(&out, &bytes).map_err(|e| e.to_string())?;
    println!(
        "{} 字节 → {}（耗时 {} ms）",
        bytes.len(),
        out.display(),
        started.elapsed().as_millis()
    );

    // 顺便验证 cpui 能直接解码这张 PNG，界面里就能当图片显示。
    match cpui::Bitmap::from_png(&bytes) {
        Ok(bitmap) => println!("cpui 解码成功：{:?}", bitmap.size()),
        Err(err) => println!("cpui 解码失败：{err}"),
    }
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    println!("这个试验只在 Windows 上有意义");
}
