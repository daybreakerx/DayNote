use std::path::Path;

use daynote_core::sha256_hex;

const KEYRING_SERVICE: &str = "DayNote";

/// Computes an isolated OS Keyring key so `pnpm tauri dev` (or `DAYNOTE_DIR` override)
/// never clobbers the production DayNote credential.
///
/// - Dev:  `DayNote:dev:<profile_hash>`
/// - Prod: `DayNote:prod:<account_id>`
pub fn build_keyring_username(account_id: &str, config_dir: &Path) -> String {
    let is_dev = cfg!(debug_assertions)
        || std::env::var_os("DAYNOTE_DIR").is_some()
        || std::env::var_os("DAYNOTE_PROFILE_DIR").is_some();
    if is_dev {
        let seed = format!("{}:{}", config_dir.to_string_lossy(), account_id);
        let hash = sha256_hex(seed.as_bytes());
        format!("DayNote:dev:{}", &hash[..16])
    } else {
        format!("DayNote:prod:{account_id}")
    }
}

pub fn save_refresh_token(
    account_id: &str,
    config_dir: &Path,
    refresh_token: &str,
) -> Result<(), String> {
    let username = build_keyring_username(account_id, config_dir);
    let entry = keyring::Entry::new(KEYRING_SERVICE, &username)
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("初始化系统凭据库失败", "Failed to initialize system credential store")))?;
    entry
        .set_password(refresh_token)
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("保存登录凭据到系统凭据库失败", "Failed to save credentials to system credential store")))
}

pub fn load_refresh_token(account_id: &str, config_dir: &Path) -> Result<Option<String>, String> {
    let username = build_keyring_username(account_id, config_dir);
    let entry = keyring::Entry::new(KEYRING_SERVICE, &username)
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("初始化系统凭据库失败", "Failed to initialize system credential store")))?;
    match entry.get_password() {
        Ok(token) if !token.trim().is_empty() => Ok(Some(token)),
        Ok(_) => Ok(None),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(format!("{}: {err}", crate::i18n::pick("读取系统凭据库失败", "Failed to read system credential store"))),
    }
}

pub fn delete_refresh_token(account_id: &str, config_dir: &Path) {
    let username = build_keyring_username(account_id, config_dir);
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, &username) {
        let _ = entry.delete_credential();
    }
}
