use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppLanguage {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "en")]
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResolvedLanguage {
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "en")]
    En,
}

const LANG_ZH_CN: u8 = 0;
const LANG_EN: u8 = 1;

static CURRENT_LANG: AtomicU8 = AtomicU8::new(LANG_ZH_CN);

pub fn resolve_language(language: AppLanguage) -> ResolvedLanguage {
    match language {
        AppLanguage::ZhCn => ResolvedLanguage::ZhCn,
        AppLanguage::En => ResolvedLanguage::En,
        AppLanguage::System => {
            if crate::platform::detect_system_language_is_chinese() {
                ResolvedLanguage::ZhCn
            } else {
                ResolvedLanguage::En
            }
        }
    }
}

pub fn set_current_language(lang: ResolvedLanguage) {
    let value = match lang {
        ResolvedLanguage::ZhCn => LANG_ZH_CN,
        ResolvedLanguage::En => LANG_EN,
    };
    CURRENT_LANG.store(value, Ordering::Relaxed);
}

pub fn current_language() -> ResolvedLanguage {
    if CURRENT_LANG.load(Ordering::Relaxed) == LANG_EN {
        ResolvedLanguage::En
    } else {
        ResolvedLanguage::ZhCn
    }
}

pub fn is_en() -> bool {
    current_language() == ResolvedLanguage::En
}

#[inline]
pub fn pick<'a>(zh: &'a str, en: &'a str) -> &'a str {
    if is_en() {
        en
    } else {
        zh
    }
}

pub fn tray_tooltip(lang: ResolvedLanguage) -> &'static str {
    match (lang, cfg!(debug_assertions)) {
        (ResolvedLanguage::ZhCn, true) => "DayNote 便签 (开发测试)",
        (ResolvedLanguage::ZhCn, false) => "DayNote 便签",
        (ResolvedLanguage::En, true) => "DayNote (Dev)",
        (ResolvedLanguage::En, false) => "DayNote",
    }
}

pub fn settings_window_title(lang: ResolvedLanguage) -> &'static str {
    match lang {
        ResolvedLanguage::ZhCn => "DayNote 设置",
        ResolvedLanguage::En => "DayNote Settings",
    }
}

pub fn cheatsheet_window_title(lang: ResolvedLanguage) -> &'static str {
    match lang {
        ResolvedLanguage::ZhCn => "DayNote 语法与快捷键速查",
        ResolvedLanguage::En => "DayNote Markdown & Shortcuts",
    }
}

pub fn updater_window_title(lang: ResolvedLanguage) -> &'static str {
    match lang {
        ResolvedLanguage::ZhCn => "DayNote 更新",
        ResolvedLanguage::En => "DayNote Update",
    }
}

pub fn recovery_window_title(lang: ResolvedLanguage) -> &'static str {
    match lang {
        ResolvedLanguage::ZhCn => "DayNote 安全模式",
        ResolvedLanguage::En => "DayNote Safe Mode",
    }
}

pub fn default_note_title_prefix() -> &'static str {
    pick("新便签", "New Note")
}

pub fn conflict_invalid() -> &'static str {
    pick("快捷键格式无效", "Invalid shortcut format")
}

pub fn conflict_duplicate() -> &'static str {
    pick(
        "与另一个 DayNote 快捷键重复",
        "Conflicts with another DayNote shortcut",
    )
}

pub fn conflict_occupied() -> &'static str {
    pick(
        "该快捷键已被系统或其他程序占用，请更换",
        "This shortcut is already in use by the system or another app",
    )
}

pub fn update_duplicate_error() -> &'static str {
    pick(
        "快捷键冲突：不同操作不能使用相同的快捷键",
        "Shortcut conflict: different actions cannot share the same shortcut",
    )
}

pub fn shortcut_occupied_error(raw: &str) -> String {
    if is_en() {
        format!("Shortcut \"{raw}\" is already in use by the system or another app")
    } else {
        format!("快捷键「{raw}」已被系统或其他程序占用，请更换")
    }
}

pub fn msix_autostart_note() -> &'static str {
    pick(
        "Microsoft Store 商店版请在 Windows「设置 → 应用 → 启动」中管理开机自启",
        "For the Microsoft Store edition, manage launch at startup in Windows Settings → Apps → Startup",
    )
}

pub fn dev_autostart_note() -> &'static str {
    pick(
        "开发测试模式已隔离系统开机自启注册表，不会覆盖正式版配置",
        "Dev mode isolates the Windows startup registry key and will not overwrite your release settings",
    )
}

pub fn no_open_note_error() -> &'static str {
    pick("请先打开一张便签", "Please open a note first")
}

pub fn login_cancelled_error() -> &'static str {
    pick("已取消登录", "Sign-in cancelled")
}

pub fn is_login_cancelled_error(err: &str) -> bool {
    err == "已取消登录" || err == "Sign-in cancelled"
}

pub fn format_core_error(err: &daynote_core::CoreError) -> String {
    format_core_error_for(err, current_language())
}

pub fn format_core_error_for(err: &daynote_core::CoreError, lang: ResolvedLanguage) -> String {
    use daynote_core::CoreError;
    if lang != ResolvedLanguage::En {
        return err.to_string();
    }
    match err {
        CoreError::InvalidTitle(reason) => format!("Invalid note title: {reason}"),
        CoreError::DuplicateTitle(title) => format!("A note named \"{title}\" already exists"),
        CoreError::EmptyImage => "Clipboard image is empty".to_string(),
        CoreError::ImageTooLarge => "Image size cannot exceed 20 MB".to_string(),
        CoreError::UnsupportedImageFormat(mime) => format!("Unsupported image format: {mime}"),
        CoreError::InvalidImagePath => "Invalid image path".to_string(),
        CoreError::ImagePathOutOfBounds => "Image path is outside the notes folder".to_string(),
        CoreError::UnsupportedImageFileType => "Unsupported image file type".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_language_respects_explicit_choice() {
        assert_eq!(resolve_language(AppLanguage::ZhCn), ResolvedLanguage::ZhCn);
        assert_eq!(resolve_language(AppLanguage::En), ResolvedLanguage::En);
    }

    #[test]
    fn window_titles_and_tray_tooltips_are_localized() {
        assert_eq!(settings_window_title(ResolvedLanguage::ZhCn), "DayNote 设置");
        assert_eq!(
            settings_window_title(ResolvedLanguage::En),
            "DayNote Settings"
        );
        assert_eq!(
            cheatsheet_window_title(ResolvedLanguage::En),
            "DayNote Markdown & Shortcuts"
        );
        assert_eq!(updater_window_title(ResolvedLanguage::En), "DayNote Update");
        assert_eq!(
            recovery_window_title(ResolvedLanguage::ZhCn),
            "DayNote 安全模式"
        );
        assert_eq!(
            recovery_window_title(ResolvedLanguage::En),
            "DayNote Safe Mode"
        );
        assert!(tray_tooltip(ResolvedLanguage::En).starts_with("DayNote"));
    }

    #[test]
    fn format_core_error_localizes_user_facing_variants() {
        assert_eq!(
            format_core_error_for(
                &daynote_core::CoreError::DuplicateTitle("Todo".to_string()),
                ResolvedLanguage::En,
            ),
            "A note named \"Todo\" already exists"
        );
        assert_eq!(
            format_core_error_for(&daynote_core::CoreError::ImageTooLarge, ResolvedLanguage::En),
            "Image size cannot exceed 20 MB"
        );
        assert_eq!(
            format_core_error_for(&daynote_core::CoreError::ImageTooLarge, ResolvedLanguage::ZhCn),
            "图片体积不能超过 20 MB"
        );
    }
}
