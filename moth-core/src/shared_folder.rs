//! Which folder another sync tool already shares, if any, for the first-run suggestion "We found a
//! Dropbox folder" (v22 request 02) and the Sync status screen. The caller lists which candidate
//! folders exist in the home folder; this only decides. See src-tauri/README.md, "First run model".

/// (provider shown to the person, folder names it uses), in the order they are preferred.
const PROVIDERS: [(&str, &[&str]); 7] = [
    ("Syncthing", &["Syncthing"]),
    ("Dropbox", &["Dropbox"]),
    ("OneDrive", &["OneDrive"]),
    ("Google Drive", &["Google Drive", "GoogleDrive"]),
    ("iCloud Drive", &["iCloud Drive", "iCloudDrive"]),
    ("Nextcloud", &["Nextcloud"]),
    ("Sync", &["Sync"]),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedFolder {
    pub provider: &'static str,
    /// The folder's name inside the home folder, as it exists.
    pub dir_name: String,
}

/// Every folder name worth looking for, so the caller checks them all in one pass.
pub fn candidate_names() -> Vec<&'static str> {
    PROVIDERS.iter().flat_map(|(_, names)| names.iter().copied()).collect()
}

/// The preferred provider among the folders that exist. Names match without regard to case, because
/// Windows and macOS file systems do not keep it.
pub fn pick(existing: &[String]) -> Option<SharedFolder> {
    PROVIDERS.iter().find_map(|(provider, names)| {
        names.iter().find_map(|n| existing.iter().find(|e| e.eq_ignore_ascii_case(n)).map(|e| SharedFolder { provider, dir_name: e.clone() }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn nothing_found_offers_nothing() {
        assert_eq!(pick(&[]), None);
        assert_eq!(pick(&names(&["Documents", "Downloads"])), None);
    }

    #[test]
    fn the_order_is_syncthing_dropbox_onedrive_google_drive_icloud() {
        let all = ["iCloudDrive", "Google Drive", "OneDrive", "Dropbox", "Syncthing"];
        let mut left: Vec<&str> = all.to_vec();
        for expected in ["Syncthing", "Dropbox", "OneDrive", "Google Drive", "iCloud Drive"] {
            assert_eq!(pick(&names(&left)).unwrap().provider, expected);
            left.pop();
        }
        assert_eq!(pick(&names(&left)), None);
    }

    #[test]
    fn either_spelling_of_a_provider_counts_and_the_real_name_is_kept() {
        assert_eq!(pick(&names(&["GoogleDrive"])), Some(SharedFolder { provider: "Google Drive", dir_name: "GoogleDrive".into() }));
        assert_eq!(pick(&names(&["iCloud Drive"])).unwrap().dir_name, "iCloud Drive");
        assert_eq!(pick(&names(&["dropbox"])), Some(SharedFolder { provider: "Dropbox", dir_name: "dropbox".into() }));
    }

    #[test]
    fn the_older_extras_come_after_the_five() {
        assert_eq!(pick(&names(&["Nextcloud", "iCloudDrive"])).unwrap().provider, "iCloud Drive");
        assert_eq!(pick(&names(&["Sync", "Nextcloud"])).unwrap().provider, "Nextcloud");
    }

    #[test]
    fn every_candidate_name_is_listed_once() {
        let c = candidate_names();
        assert!(c.contains(&"Dropbox") && c.contains(&"iCloudDrive") && c.contains(&"Syncthing"));
        let mut sorted = c.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), c.len());
    }
}
