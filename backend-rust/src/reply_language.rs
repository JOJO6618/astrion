//! Conversation language is independent of the language used to draw the settings UI.
use icu_locale_core::LanguageIdentifier;
use serde_json::Value;

pub(crate) fn preference(raw: &str) -> Option<String> {
    if raw == "auto" {
        return Some(raw.into());
    }
    tag(raw)
}

fn tag(raw: &str) -> Option<String> {
    if raw.len() > 80 || raw.eq_ignore_ascii_case("auto") {
        return None;
    }
    let id: LanguageIdentifier = raw.parse().ok()?;
    (!id.language.is_unknown()).then(|| id.to_string())
}

pub(crate) fn instruction(prefs: &Value) -> String {
    resolve(prefs, system_language)
}

fn resolve(prefs: &Value, detect: impl FnOnce() -> Option<String>) -> String {
    if let Some(language) = prefs["reply_language"].as_str().and_then(tag) {
        return format!(
            "用户选择的回复语言为 {language}。主动问候和日常回复使用该语言；用户明确指定本次输出语言时按本次要求。"
        );
    }
    let default = match detect() {
        Some(language) => format!("电脑系统首选语言为 {language}"),
        None => format!(
            "未能识别电脑语言，默认回复语言为 {}",
            prefs["ui_locale"]
                .as_str()
                .and_then(tag)
                .unwrap_or_else(|| "en".into())
        ),
    };
    format!(
        "回复语言为自动检测，{default}。有真人发言时跟随用户使用的语言；主动问候等尚无真人语言线索的消息使用上述默认语言。用户明确指定本次输出语言时按本次要求。"
    )
}

#[cfg(target_os = "macos")]
fn system_language() -> Option<String> {
    use std::ffi::{CStr, c_char, c_void};
    type Ref = *const c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFLocaleCopyPreferredLanguages() -> Ref;
        fn CFArrayGetCount(array: Ref) -> isize;
        fn CFArrayGetValueAtIndex(array: Ref, index: isize) -> Ref;
        fn CFStringGetCString(string: Ref, buf: *mut c_char, size: isize, encoding: u32) -> u8;
        fn CFRelease(value: Ref);
    }
    // The Copy rule gives us ownership of the array; its CFStrings are borrowed.
    unsafe {
        let languages = CFLocaleCopyPreferredLanguages();
        if languages.is_null() {
            return None;
        }
        let result = (0..CFArrayGetCount(languages)).find_map(|i| {
            let s = CFArrayGetValueAtIndex(languages, i);
            let mut buf = [0 as c_char; 128];
            if CFStringGetCString(s, buf.as_mut_ptr(), buf.len() as isize, 0x08000100) == 0 {
                return None;
            }
            tag(CStr::from_ptr(buf.as_ptr()).to_str().ok()?)
        });
        CFRelease(languages);
        result
    }
}

#[cfg(windows)]
fn system_language() -> Option<String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let (mut count, mut len) = (0, 0);
    // The first call reports the required MULTI_SZ length in UTF-16 code units.
    unsafe {
        if GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            std::ptr::null_mut(),
            &mut len,
        ) == 0
        {
            return None;
        }
        let mut buf = vec![0; len as usize];
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buf.as_mut_ptr(), &mut len)
            == 0
        {
            return None;
        }
        buf.split(|&c| c == 0)
            .find_map(|s| tag(&String::from_utf16(s).ok()?))
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn system_language() -> Option<String> {
    ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|key| std::env::var(key).ok())
        .find_map(|list| {
            list.split(':').find_map(|s| {
                let locale = s.split(['.', '@']).next()?.replace('_', "-");
                if matches!(locale.as_str(), "POSIX" | "C") {
                    None
                } else {
                    tag(&locale)
                }
            })
        })
}

#[cfg(test)]
#[path = "../../test/2026-12-09_回复语言/reply_language.rs"]
mod tests;
