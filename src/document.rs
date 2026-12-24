//! 文件读写与目录扫描。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::i18n::{self, Lang};

pub fn is_markdown(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .as_deref(),
        Some("md" | "markdown" | "mdown" | "mkd" | "mdx" | "txt")
    )
}

/// 能打开的单文件大小上限：再大就不像是拿来编辑的 Markdown 了
/// （几 MB 的纯文本让预览逐行排版也会明显卡顿）。
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// 前 64 KB 里出现 NUL 字节就当成二进制。PDF、图片、exe 都命中。
fn looks_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(64 * 1024).any(|byte| *byte == 0)
}

pub fn read_file(path: &Path, lang: Lang) -> io::Result<String> {
    let size = fs::metadata(path)?.len();
    if size > MAX_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            i18n::tf(
                lang,
                || {
                    format!(
                        "文件 {:.1} MB，超过 {} MB 的编辑上限",
                        size as f64 / 1_048_576.0,
                        MAX_FILE_BYTES / 1_048_576
                    )
                },
                || {
                    format!(
                        "The file is {:.1} MB, over the {} MB editing limit",
                        size as f64 / 1_048_576.0,
                        MAX_FILE_BYTES / 1_048_576
                    )
                },
            ),
        ));
    }
    let bytes = fs::read(path)?;
    if looks_binary(&bytes) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            i18n::t(
                lang,
                "不是文本文件（含二进制内容），只接受 Markdown 文本",
                "Not a text file (it contains binary data); only Markdown text is accepted",
            ),
        ));
    }
    // 简单处理 BOM
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        Ok(String::from_utf8_lossy(&bytes[3..]).into_owned())
    } else {
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

pub fn write_file(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    fs::write(path, text.as_bytes())
}

/// 列出目录下的 Markdown 文件（不递归，按文件名排序）。
pub fn scan_folder(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && is_markdown(&path) {
                files.push(path);
            }
        }
    }
    files.sort_by(|a, b| {
        a.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
            .cmp(
                &b.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
            )
    });
    files
}

/// 字节偏移 → (行号, 列号)，均为 0 基，列按字符计。
pub fn line_col(text: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(text.len());
    let mut line = 0;
    let mut line_start = 0;
    for (idx, ch) in text.char_indices() {
        if idx >= offset {
            break;
        }
        if ch == '\n' {
            line += 1;
            line_start = idx + 1;
        }
    }
    let col = text[line_start..offset].chars().count();
    (line, col)
}

/// 粗略的「字数」统计：中日韩字符逐字计数，西文按空白分词计数。
pub fn word_count(text: &str) -> usize {
    let mut cjk = 0usize;
    let mut latin_runs = 0usize;
    let mut in_word = false;
    for ch in text.chars() {
        let is_cjk = matches!(ch as u32,
            0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xAC00..=0xD7AF);
        if is_cjk {
            cjk += 1;
            in_word = false;
        } else if ch.is_whitespace() {
            in_word = false;
        } else if ch.is_alphanumeric() {
            if !in_word {
                latin_runs += 1;
                in_word = true;
            }
        } else {
            in_word = false;
        }
    }
    cjk + latin_runs
}

pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "untitled".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_markdown_extensions() {
        assert!(is_markdown(Path::new("a.md")));
        assert!(is_markdown(Path::new("a.MARKDOWN")));
        assert!(!is_markdown(Path::new("a.png")));
        assert!(!is_markdown(Path::new("a")));
    }

    #[test]
    fn write_then_read_roundtrip_ignores_bom() {
        let dir = std::env::temp_dir().join("cpui-md-doc-test");
        let file = dir.join("note.md");
        write_file(&file, "# 标题\n正文").unwrap();
        assert_eq!(read_file(&file, Lang::Zh).unwrap(), "# 标题\n正文");

        // 带 BOM 的文件也要能正常打开。
        fs::write(&file, {
            let mut bytes = vec![0xEF, 0xBB, 0xBF];
            bytes.extend_from_slice("# 标题".as_bytes());
            bytes
        })
        .unwrap();
        assert_eq!(read_file(&file, Lang::Zh).unwrap(), "# 标题");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scans_only_markdown_sorted() {
        let dir = std::env::temp_dir().join("cpui-md-scan-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        write_file(&dir.join("b.md"), "b").unwrap();
        write_file(&dir.join("A.md"), "a").unwrap();
        write_file(&dir.join("pic.png"), "x").unwrap();

        let names: Vec<String> = scan_folder(&dir).iter().map(|p| file_name(p)).collect();
        assert_eq!(names, vec!["A.md".to_string(), "b.md".to_string()]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_binary_content() {
        let dir = std::env::temp_dir().join("cpui-md-doc-binary-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // 扩展名是 .md，但内容是二进制（PDF 片段），也不能当正文读进来。
        let file = dir.join("fake.md");
        fs::write(&file, b"%PDF-1.7\n1 0 obj\nstream\n\x00\x01\nendstream\n").unwrap();
        let err = read_file(&file, Lang::Zh).expect_err("含 NUL 的文件应被拒绝");
        assert!(
            err.to_string().contains("不是文本文件"),
            "错误信息应说明是二进制：{err}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn line_col_counts_chars() {
        let text = "ab\n中文";
        assert_eq!(line_col(text, 0), (0, 0));
        assert_eq!(line_col(text, 3), (1, 0));
        // “中” 占三个字节，偏移 6 是第二行的第二个字符之前。
        assert_eq!(line_col(text, 6), (1, 1));
        // 超出长度时夹到最后。
        assert_eq!(line_col(text, 999), (1, 2));
    }

    #[test]
    fn word_count_mixes_cjk_and_latin() {
        assert_eq!(word_count("中文 三个"), 4);
        assert_eq!(word_count("hello world"), 2);
        assert_eq!(word_count("用 Rust 写 UI"), 4);
    }
}
