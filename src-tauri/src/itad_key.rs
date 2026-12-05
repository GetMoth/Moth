use std::path::{Path, PathBuf};

use moth_core::secrets::SecretState;

use crate::wiping::Wiping;

pub const FIELD: &str = "itad_api_key";

pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FIELD)
}

pub fn load(data_dir: &Path) -> Option<String> {
    crate::secrets::load_text(&path(data_dir)).map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

pub fn looks_valid(key: &str) -> bool {
    !key.is_empty() && key.len() <= 128 && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn save_checked(data_dir: &Path, key: &str, wiping: &Wiping, verify: impl Fn(&str) -> Result<(), String>) -> Result<(), String> {
    let key = key.trim();
    if !looks_valid(key) {
        return Err(moth_core::i18n::i18n_key("That does not look like an IsThereAnyDeal key.").into());
    }
    wiping.check()?;
    verify(key)?;
    wiping.check()?;
    crate::secrets::save(&path(data_dir), key.as_bytes()).map_err(|e| e.to_string())
}

pub fn clear(data_dir: &Path) -> Result<(), String> {
    crate::secrets::remove(&path(data_dir)).map_err(|e| e.to_string())
}

pub fn saved(data_dir: &Path) -> Result<bool, String> {
    match crate::secrets::state(&path(data_dir)) {
        SecretState::Present => Ok(true),
        SecretState::Absent => Ok(false),
        SecretState::Locked(_) => Err(moth_core::i18n::i18n_key("Your keychain is locked, so Moth cannot tell whether an IsThereAnyDeal key is saved.").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moth-itadkey-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_key_the_service_refuses_is_not_saved_and_an_accepted_one_is_trimmed_and_kept() {
        let dir = scratch("refused");
        assert!(save_checked(&dir, "badkey", &Wiping::default(), |_| Err("no".into())).is_err());
        assert_eq!(saved(&dir), Ok(false));
        assert_eq!(save_checked(&dir, " goodkey\n", &Wiping::default(), |k| if k == "goodkey" { Ok(()) } else { Err("untrimmed".into()) }), Ok(()));
        assert_eq!(saved(&dir), Ok(true));
        assert_eq!(load(&dir), Some("goodkey".into()));
        clear(&dir).unwrap();
        assert_eq!((saved(&dir), load(&dir)), (Ok(false), None));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_pasted_mistake_is_refused_before_any_check() {
        let dir = scratch("format");
        for bad in ["", "  ", "a b", "key\u{e9}", &"x".repeat(129)] {
            assert!(save_checked(&dir, bad, &Wiping::default(), |_| panic!("no call for a mistake")).is_err(), "{bad:?}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
