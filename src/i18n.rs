//! 界面语言：中文 / English 双语。
//!
//! 文案不集中放在一张表里，而是写在调用点、两种语言并排给：
//! `t(lang, "打开", "Open")`。这样改一个按钮不用在两张表之间来回找，
//! 也不会出现「中文加了、英文忘了」的 key 对不上。
//! 带变量的用 `tf(lang, || format!(…), || format!(…))`。
//!
//! 语言选择存在 `%LOCALAPPDATA%\markdown-editor\settings.txt`（一行 `lang=zh`），
//! 没有这份文件时按系统界面语言判断。

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Zh,
    En,
}

impl Lang {
    pub fn toggled(self) -> Self {
        match self {
            Self::Zh => Self::En,
            Self::En => Self::Zh,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Zh => "zh",
            Self::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_lowercase().as_str() {
            "zh" | "zh-cn" | "zh-hans" => Some(Self::Zh),
            "en" | "en-us" | "en-gb" => Some(Self::En),
            _ => None,
        }
    }

    /// 顶栏语言按钮上写的是「另一门语言」，点一下切过去。
    pub fn switch_label(self) -> &'static str {
        match self {
            Self::Zh => "EN",
            Self::En => "中文",
        }
    }

    pub fn switch_tooltip(self) -> &'static str {
        match self {
            Self::Zh => "Switch to English",
            Self::En => "切换到中文",
        }
    }
}

/// 取一条双语文案。
pub fn t(lang: Lang, zh: &'static str, en: &'static str) -> &'static str {
    match lang {
        Lang::Zh => zh,
        Lang::En => en,
    }
}

/// 带变量的文案：两种语言各自拼，只有被选中的那个闭包会执行。
pub fn tf(lang: Lang, zh: impl FnOnce() -> String, en: impl FnOnce() -> String) -> String {
    match lang {
        Lang::Zh => zh(),
        Lang::En => en(),
    }
}

fn settings_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|dir| {
        PathBuf::from(dir)
            .join("markdown-editor")
            .join("settings.txt")
    })
}

/// 启动时定语言：设置文件优先，其次看系统界面语言。
pub fn load_lang() -> Lang {
    if let Some(path) = settings_path() {
        if let Ok(text) = std::fs::read_to_string(&path) {
            for line in text.lines() {
                if let Some(value) = line.trim().strip_prefix("lang=") {
                    if let Some(lang) = Lang::from_code(value) {
                        return lang;
                    }
                }
            }
        }
    }
    system_lang()
}

/// 记住语言选择，下次启动沿用。
pub fn save_lang(lang: Lang) {
    if let Some(path) = settings_path() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, format!("lang={}\n", lang.code()));
    }
}

/// 系统界面语言：Windows 上取 `GetUserDefaultUILanguage`，主语言是中文就中文，其余英文。
fn system_lang() -> Lang {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::GetUserDefaultUILanguage;
        // 低 10 位是主语言 ID，0x04 是中文（简体 / 繁体都算）。
        // SAFETY: 这个 API 只读当前用户的界面语言，没有前置条件。
        let id = unsafe { GetUserDefaultUILanguage() };
        if id & 0x03FF == 0x04 {
            return Lang::Zh;
        }
    }
    Lang::En
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_between_two_languages() {
        assert_eq!(Lang::Zh.toggled(), Lang::En);
        assert_eq!(Lang::En.toggled(), Lang::Zh);
    }

    #[test]
    fn parses_codes() {
        assert_eq!(Lang::from_code("zh"), Some(Lang::Zh));
        assert_eq!(Lang::from_code(" ZH-CN "), Some(Lang::Zh));
        assert_eq!(Lang::from_code("en"), Some(Lang::En));
        assert_eq!(Lang::from_code("fr"), None);
    }

    #[test]
    fn picks_each_language() {
        assert_eq!(t(Lang::Zh, "打开", "Open"), "打开");
        assert_eq!(t(Lang::En, "打开", "Open"), "Open");
        assert_eq!(
            tf(
                Lang::En,
                || "已用 1 秒".to_string(),
                || "1s elapsed".to_string()
            ),
            "1s elapsed"
        );
    }
}
