//! Local player profile: nickname and money balance.
//!
//! Username lives in `profile.json` beside settings. Money is a wallet in
//! pence so the HUD can show a real balance before selling exists. Nothing
//! here awards the locked £3000 silo reward; that loop is not in the build yet.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::settings::settings_path;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProfileFile {
    #[serde(default = "default_name")]
    username: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WalletFile {
    #[serde(default)]
    pence: i64,
}

fn default_name() -> String {
    "Farmer".into()
}

fn profile_path() -> PathBuf {
    settings_path()
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("profile.json")
}

fn wallet_path() -> PathBuf {
    settings_path()
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("wallet.json")
}

/// Nickname shown on the HUD. Falls back to Farmer when no profile is saved.
pub fn nickname() -> String {
    match fs::read_to_string(profile_path()) {
        Ok(text) => serde_json::from_str::<ProfileFile>(&text)
            .ok()
            .map(|p| {
                let name = p.username.trim();
                if name.is_empty() {
                    default_name()
                } else {
                    name.chars().take(16).collect()
                }
            })
            .unwrap_or_else(default_name),
        Err(_) => default_name(),
    }
}

/// Wallet balance in pence. Missing file means a new farm with no sales yet.
pub fn money_pence() -> i64 {
    match fs::read_to_string(wallet_path()) {
        Ok(text) => serde_json::from_str::<WalletFile>(&text)
            .map(|w| w.pence)
            .unwrap_or(0),
        Err(_) => 0,
    }
}

pub fn format_money(pence: i64) -> String {
    let sign = if pence < 0 { "-" } else { "" };
    let abs = pence.unsigned_abs();
    format!("{sign}£{}.{:02}", abs / 100, abs % 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_formats_pounds_and_pence() {
        assert_eq!(format_money(0), "£0.00");
        assert_eq!(format_money(300_000), "£3000.00");
        assert_eq!(format_money(-125), "-£1.25");
    }
}
