use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileKind {
    Excel,
    Word,
}

impl FileKind {
    pub fn from_ext(ext: &str) -> Option<FileKind> {
        let e = ext.to_ascii_lowercase();
        match e.as_str() {
            "xlsx" | "xls" | "xlsm" | "xlsb" | "xltx" | "xltm" | "csv" => Some(FileKind::Excel),
            "docx" | "doc" | "docm" | "dotx" | "rtf" => Some(FileKind::Word),
            _ => None,
        }
    }

    /// Human readable label, as shown in the UI and the CSV export.
    pub fn label(self) -> &'static str {
        match self {
            FileKind::Excel => "Excel",
            FileKind::Word => "Word",
        }
    }
}

/// Returns the file extension of `file_name`, or `None` when there is none.
pub fn extension_of(file_name: &str) -> Option<&str> {
    match file_name.rfind('.') {
        Some(idx) if idx + 1 < file_name.len() => Some(&file_name[idx + 1..]),
        _ => None,
    }
}

/// Returns the file name without its extension.
pub fn stem_of(file_name: &str) -> &str {
    match extension_of(file_name) {
        Some(_) => match file_name.rfind('.') {
            Some(idx) => &file_name[..idx],
            None => file_name,
        },
        None => file_name,
    }
}

/// True for names that must never be picked up: Office lock files and
/// Windows/system files.
pub fn is_skipped_name(file_name: &str) -> bool {
    if file_name.starts_with("~$") || file_name.starts_with('~') {
        return true;
    }
    matches!(file_name, "Thumbs.db" | "desktop.ini" | ".DS_Store")
}

/// True when the directory (by name) must never be descended into.
pub fn is_skipped_dir_name(dir_name: &str) -> bool {
    matches!(dir_name, "$RECYCLE.BIN" | "System Volume Information")
}

/// Classifies a file name into a supported kind, or `None` when unsupported.
pub fn classify(file_name: &str) -> Option<FileKind> {
    if is_skipped_name(file_name) {
        return None;
    }
    let ext = extension_of(file_name)?;
    FileKind::from_ext(ext)
}

/// Which side of a batch check a file was found on.
///
/// `None` in the duplicate finder, where every folder is scanned the same way
/// and there is nothing to distinguish.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileSource {
    Main,
    Batch,
}

impl FileSource {
    /// Human readable label, as shown in the UI and the CSV export.
    pub fn label(self) -> &'static str {
        match self {
            FileSource::Main => "Main",
            FileSource::Batch => "New batch",
        }
    }
}

/// A single file as reported to the UI. Metadata only, never read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub folder: String,
    pub ext: String,
    pub kind: FileKind,
    pub modified_iso: String,
    pub size_bytes: u64,
    pub is_newest: bool,
    /// Set only by the batch check, which scans two sides.
    #[serde(default)]
    pub source: Option<FileSource>,
}

/// A set of files believed to belong to the same person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub display_name: String,
    pub key: String,
    pub low_confidence: bool,
    pub files: Vec<FileEntry>,
}

/// A group produced by the batch check, which additionally reports whether the
/// newest file in the group came from the new batch.
///
/// Kept separate from [`Group`] so the duplicate finder's result shape, and its
/// existing export, stay exactly as they were.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchGroup {
    pub display_name: String,
    pub key: String,
    pub low_confidence: bool,
    pub batch_newer: bool,
    pub files: Vec<FileEntry>,
}

/// Totals shown in the batch summary line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchCounts {
    pub batch_matched: usize,
    pub batch_not_in_main: usize,
    pub batch_unparsed: usize,
}

/// A file whose name produced an empty name key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnparsedFile {
    pub name: String,
    pub path: String,
    pub folder: String,
    pub ext: String,
    pub kind: FileKind,
    pub modified_iso: String,
    pub size_bytes: u64,
}

/// The complete result of one scan.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub total_files: usize,
    pub skipped_items: usize,
    pub exact_groups: Vec<Group>,
    pub possible_groups: Vec<Group>,
    pub unparsed: Vec<UnparsedFile>,
}

/// Which of the two scans is currently running, so the UI can say so.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanPhase {
    #[default]
    Main,
    Batch,
}

/// The complete result of a batch check.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchResult {
    pub total_main_files: usize,
    pub total_batch_files: usize,
    pub skipped_items: usize,
    /// Keys present on both sides.
    pub match_groups: Vec<BatchGroup>,
    /// Batch keys that only a fuzzy match would pair with a main key.
    pub possible_groups: Vec<BatchGroup>,
    /// Batch keys with no main counterpart, grouped so batch-internal
    /// duplicates stay together.
    pub not_in_main: Vec<BatchGroup>,
    pub unparsed_batch: Vec<UnparsedFile>,
    pub counts: BatchCounts,
}

/// Progress payload emitted roughly ten times per second while scanning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub files_seen: usize,
    pub folders_visited: usize,
    pub phase: ScanPhase,
}

/// Formats a `SystemTime` as an RFC 3339 UTC timestamp.
pub fn to_rfc3339(time: SystemTime) -> String {
    let Ok(since_epoch) = time.duration_since(UNIX_EPOCH) else {
        return String::new();
    };

    match OffsetDateTime::from_unix_timestamp(since_epoch.as_secs() as i64) {
        Ok(dt) => dt.format(&Rfc3339).unwrap_or_default(),
        Err(_) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_supported_extensions_case_insensitively() {
        assert_eq!(classify("report.XLSX"), Some(FileKind::Excel));
        assert_eq!(classify("report.Csv"), Some(FileKind::Excel));
        assert_eq!(classify("report.XLSB"), Some(FileKind::Excel));
        assert_eq!(classify("report.Rtf"), Some(FileKind::Word));
        assert_eq!(classify("report.docm"), Some(FileKind::Word));
    }

    #[test]
    fn rejects_unsupported_and_extensionless_names() {
        assert_eq!(classify("photo.png"), None);
        assert_eq!(classify("notes"), None);
        assert_eq!(classify("archive.zip"), None);
    }

    #[test]
    fn skips_office_lock_files() {
        assert_eq!(classify("~$Rey, Martin.xlsx"), None);
        assert_eq!(classify("~WRL0001.tmp"), None);
        assert_eq!(classify("Thumbs.db"), None);
    }

    #[test]
    fn skips_system_directories() {
        assert!(is_skipped_dir_name("$RECYCLE.BIN"));
        assert!(is_skipped_dir_name("System Volume Information"));
        assert!(!is_skipped_dir_name("Service Records"));
    }

    #[test]
    fn stem_and_extension_split_on_last_dot() {
        assert_eq!(stem_of("Rey, Martin.xlsx"), "Rey, Martin");
        assert_eq!(stem_of("report.final.v2.docx"), "report.final.v2");
        assert_eq!(stem_of("noext"), "noext");
        assert_eq!(extension_of("noext"), None);
        assert_eq!(extension_of("trailing."), None);
    }

    #[test]
    fn labels_kinds_for_display() {
        assert_eq!(FileKind::Excel.label(), "Excel");
        assert_eq!(FileKind::Word.label(), "Word");
    }

    #[test]
    fn formats_epoch_as_rfc3339() {
        let ts = UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        assert_eq!(to_rfc3339(ts), "2023-11-14T22:13:20Z");
    }

    #[test]
    fn formats_pre_epoch_times_as_empty() {
        let ts = UNIX_EPOCH - std::time::Duration::from_secs(10);
        assert_eq!(to_rfc3339(ts), "");
    }
}
