use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::normalize::DEFAULT_NOISE_WORDS;
use crate::rename::RenameRules;

/// File name of the settings document inside the app data directory.
pub const SETTINGS_FILE: &str = "settings.json";

/// User preferences, persisted as JSON in the app data directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub folders: Vec<String>,
    pub noise_words: Vec<String>,
    pub fuzzy: bool,
    /// `"system"`, `"light"` or `"dark"`.
    pub theme: String,
    /// The cleaned folder the batch check compares against, remembered between
    /// launches. `None` until the user picks one.
    pub main_folder: Option<String>,
    /// Folders selected in the Rename section (persisted separately).
    pub rename_folders: Vec<String>,
    /// Rename rule setup (rules off by default in a fresh install).
    pub rename_rules: RenameRules,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            folders: Vec::new(),
            noise_words: DEFAULT_NOISE_WORDS
                .iter()
                .map(|w| w.to_string())
                .collect(),
            fuzzy: false,
            theme: "system".to_string(),
            main_folder: None,
            rename_folders: Vec::new(),
            rename_rules: RenameRules::default(),
        }
    }
}

impl Settings {
    /// Reads settings from `dir`, falling back to defaults when the file is
    /// missing or unreadable.
    ///
    /// A corrupt file is not an error: the user gets defaults rather than a
    /// failed launch.
    pub fn load(dir: &Path) -> Settings {
        let path = settings_path(dir);
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return Settings::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    /// Writes settings to `dir/settings.json`, creating the directory if needed.
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
        let path = settings_path(dir);
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| format!("could not write {}: {e}", path.display()))
    }
}

fn settings_path(dir: &Path) -> PathBuf {
    dir.join(SETTINGS_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!("nametwin-settings-{tag}-{unique}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn defaults_match_the_documented_preferences() {
        let settings = Settings::default();
        assert!(settings.folders.is_empty());
        assert!(!settings.fuzzy);
        assert_eq!(settings.theme, "system");
        assert_eq!(settings.noise_words.len(), DEFAULT_NOISE_WORDS.len());
        assert!(settings.noise_words.iter().any(|w| w == "service"));
    }

    #[test]
    fn round_trips_through_disk() {
        let dir = TempDir::new("roundtrip");
        let settings = Settings {
            folders: vec!["C:\\a".into(), "D:\\b".into()],
            noise_words: vec!["record".into()],
            fuzzy: true,
            theme: "dark".into(),
            main_folder: Some("C:\\main".into()),
            rename_folders: vec!["C:\\rename".into()],
            rename_rules: crate::rename::RenameRules::default(),
        };

        settings.save(&dir.0).unwrap();
        assert_eq!(Settings::load(&dir.0), settings);
    }

    #[test]
    fn missing_file_yields_defaults() {
        let dir = TempDir::new("missing");
        assert_eq!(Settings::load(&dir.0), Settings::default());
    }

    #[test]
    fn corrupt_file_yields_defaults_instead_of_failing() {
        let dir = TempDir::new("corrupt");
        std::fs::write(settings_path(&dir.0), b"{ not valid json").unwrap();
        assert_eq!(Settings::load(&dir.0), Settings::default());
    }

    #[test]
    fn partial_json_fills_in_the_remaining_fields() {
        let dir = TempDir::new("partial");
        std::fs::write(settings_path(&dir.0), br#"{"folders":["C:\\only"]}"#).unwrap();

        let loaded = Settings::load(&dir.0);
        assert_eq!(loaded.folders, vec!["C:\\only".to_string()]);
        assert!(!loaded.fuzzy);
        assert_eq!(loaded.theme, "system");
    }

    #[test]
    fn save_creates_a_missing_directory() {
        let dir = TempDir::new("mkdir");
        let nested = dir.0.join("a").join("b");
        assert!(!nested.exists());

        Settings::default().save(&nested).unwrap();
        assert!(nested.join(SETTINGS_FILE).exists());
    }

    #[test]
    fn persisted_json_uses_camel_case_keys() {
        let settings = Settings::default();
        let json = serde_json::to_string(&settings).unwrap();
        assert!(json.contains("\"noiseWords\""));
        assert!(json.contains("\"fuzzy\""));
        assert!(json.contains("\"theme\""));
    }

    #[test]
    fn the_main_folder_is_remembered_between_launches() {
        let dir = TempDir::new("main-folder");
        let settings = Settings {
            main_folder: Some("C:\\Archive\\Main".to_string()),
            ..Settings::default()
        };

        settings.save(&dir.0).unwrap();
        assert_eq!(Settings::load(&dir.0).main_folder.as_deref(), Some("C:\\Archive\\Main"));
        assert!(serde_json::to_string(&settings)
            .unwrap()
            .contains("\"mainFolder\""));
    }

    #[test]
    fn an_absent_main_folder_falls_back_to_none() {
        let dir = TempDir::new("no-main-folder");
        // A settings file written before the batch mode existed.
        std::fs::write(settings_path(&dir.0), br#"{"folders":["C:\\a"]}"#).unwrap();

        let loaded = Settings::load(&dir.0);
        assert_eq!(loaded.main_folder, None);
        assert_eq!(loaded.folders, vec!["C:\\a".to_string()]);
    }

    #[test]
    fn a_corrupt_main_folder_value_falls_back_to_none() {
        let dir = TempDir::new("corrupt-main-folder");
        // A number where a string belongs must not poison the whole document.
        std::fs::write(
            settings_path(&dir.0),
            br#"{"folders":["C:\\a"],"mainFolder":42}"#,
        )
        .unwrap();

        // The document still fails to parse, so defaults win entirely rather
        // than a half-read value.
        let loaded = Settings::load(&dir.0);
        assert_eq!(loaded.main_folder, None);
    }

    #[test]
    fn a_null_main_folder_is_accepted() {
        let dir = TempDir::new("null-main-folder");
        std::fs::write(settings_path(&dir.0), br#"{"mainFolder":null}"#).unwrap();
        assert_eq!(Settings::load(&dir.0).main_folder, None);
    }
}
