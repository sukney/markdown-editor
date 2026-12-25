//! 预览里的图片：把 Markdown 里的地址解析成本地文件并解码成位图，带一层缓存。
//!
//! 只支持本地文件（相对当前文档、绝对路径、`file://`）。网络图片不下载，
//! 免得编辑器在预览时发请求；这一类会落到占位提示上。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use cpui::Bitmap;

/// 缓存上限：超过就整批清掉重来，够用且不用实现淘汰策略。
const CAPACITY: usize = 48;

#[derive(Default)]
pub struct ImageCache {
    decoded: HashMap<PathBuf, Option<Bitmap>>,
}

impl ImageCache {
    /// 取一张图。`src` 是 Markdown 里写的地址，`base` 是当前文档所在目录。
    /// 返回 `None` 表示这个地址取不到图（远程、不存在、格式不支持）。
    pub fn get(&mut self, src: &str, base: Option<&Path>) -> Option<&Bitmap> {
        let path = resolve(src, base)?;
        if !self.decoded.contains_key(&path) {
            if self.decoded.len() >= CAPACITY {
                self.decoded.clear();
            }
            let bitmap = load(&path);
            self.decoded.insert(path.clone(), bitmap);
        }
        self.decoded.get(&path).and_then(|b| b.as_ref())
    }
}

/// 把 Markdown 里的图片地址变成磁盘路径；取不到就返回 `None`。
pub fn resolve(src: &str, base: Option<&Path>) -> Option<PathBuf> {
    let src = src.trim();
    if src.is_empty() {
        return None;
    }
    let lower = src.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:")
        || lower.starts_with("//")
    {
        return None;
    }
    let raw = if let Some(rest) = lower.strip_prefix("file://") {
        // file:///C:/a/b.png → C:/a/b.png；URL 编码的 %20 之类按原样留着更常见。
        let original = &src[7..];
        let _ = rest;
        original.trim_start_matches('/').to_string()
    } else {
        src.to_string()
    };
    let decoded = percent_decode(&raw);
    let path = PathBuf::from(decoded.replace('\\', "/"));
    if path.is_absolute() {
        return Some(path);
    }
    base.map(|dir| dir.join(path))
}

/// 只处理 `%20` 这类常见转义，够覆盖文件名里的空格。
pub(crate) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(value) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn load(path: &Path) -> Option<Bitmap> {
    let bytes = std::fs::read(path).ok()?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => Bitmap::from_jpeg(&bytes).ok(),
        "webp" => Bitmap::from_webp(&bytes).ok(),
        // png 以及没写后缀的都按 png 试，很多截图就是无后缀存下来的。
        _ => Bitmap::from_png(&bytes).ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_against_document_folder() {
        let base = Path::new("D:/notes");
        let path = resolve("pics/a.png", Some(base)).unwrap();
        assert_eq!(path, Path::new("D:/notes").join("pics/a.png"));
    }

    #[test]
    fn resolves_absolute_and_file_url() {
        assert_eq!(
            resolve("D:/notes/a.png", None).unwrap(),
            PathBuf::from("D:/notes/a.png")
        );
        assert_eq!(
            resolve("file:///D:/notes/a.png", None).unwrap(),
            PathBuf::from("D:/notes/a.png")
        );
    }

    #[test]
    fn decodes_percent_escapes() {
        let path = resolve("my%20pic.png", Some(Path::new("D:/n"))).unwrap();
        assert!(path.to_string_lossy().ends_with("my pic.png"));
    }

    #[test]
    fn ignores_remote_and_empty_sources() {
        assert!(resolve("https://example.com/a.png", Some(Path::new("D:/n"))).is_none());
        assert!(resolve("data:image/png;base64,AAAA", None).is_none());
        assert!(resolve("   ", None).is_none());
    }

    #[test]
    fn missing_file_is_cached_as_none() {
        let mut cache = ImageCache::default();
        assert!(
            cache
                .get("nope.png", Some(Path::new("D:/definitely/not/here")))
                .is_none()
        );
        assert!(
            cache
                .get("nope.png", Some(Path::new("D:/definitely/not/here")))
                .is_none()
        );
    }
}
