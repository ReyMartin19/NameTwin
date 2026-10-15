use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use walkdir::WalkDir;

use crate::model::{
    classify, extension_of, stem_of, FileEntry, ScanPhase, ScanProgress, UnparsedFile,
};
use crate::normalize::{name_key, NoiseWords};

/// Minimum interval between progress events.
const PROGRESS_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);

/// A file that passed the type filter, with its computed name key.
#[derive(Debug, Clone)]
pub struct ScannedFile {
    pub entry: FileEntry,
    pub key: String,
}

/// Everything a single walk produced, before grouping.
#[derive(Debug, Default)]
pub struct ScanOutput {
    pub files: Vec<ScannedFile>,
    pub unparsed: Vec<UnparsedFile>,
    pub skipped_items: usize,
}

/// Receives progress updates. Implemented by the Tauri command layer; a
/// no-op is used in tests.
pub trait ProgressSink: Send + Sync {
    fn emit(&self, progress: ScanProgress);
}

/// A progress sink that discards everything.
pub struct NullProgress;

impl ProgressSink for NullProgress {
    fn emit(&self, _progress: ScanProgress) {}
}

/// A cooperative cancellation flag shared with `cancel_scan`.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        CancelToken(Arc::new(AtomicBool::new(false)))
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    pub fn reset(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Walks every folder in `roots` and returns the matching files.
///
/// Files are never opened; only directory entries and their metadata are read.
/// Unreadable folders are skipped silently and counted.
pub fn scan_folders(
    roots: &[String],
    noise: &NoiseWords,
    cancel: &CancelToken,
    progress: &dyn ProgressSink,
) -> ScanOutput {
    scan_folders_in_phase(roots, noise, cancel, progress, ScanPhase::Main)
}

/// Same as [`scan_folders`], but tags every progress event with the phase being
/// scanned, so the batch check can say which side it is on.
pub fn scan_folders_in_phase(
    roots: &[String],
    noise: &NoiseWords,
    cancel: &CancelToken,
    progress: &dyn ProgressSink,
    phase: ScanPhase,
) -> ScanOutput {
    let mut out = ScanOutput::default();
    let mut last_emit = Instant::now();
    let mut files_seen = 0usize;
    let mut folders_visited = 0usize;

    for root in roots {
        if cancel.is_cancelled() {
            break;
        }

        let root_path = Path::new(root);
        if !root_path.is_dir() {
            out.skipped_items += 1;
            continue;
        }

        let walker = WalkDir::new(root_path)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| {
                // Never descend into system directories or through reparse
                // points such as junctions.
                if entry.depth() == 0 {
                    return true;
                }
                if entry.file_type().is_symlink() {
                    return false;
                }
                if !entry.file_type().is_dir() {
                    return true;
                }
                match entry.file_name().to_str() {
                    Some(name) => !crate::model::is_skipped_dir_name(name),
                    None => true,
                }
            });

        for entry in walker {
            if cancel.is_cancelled() {
                return out;
            }

            let entry = match entry {
                Ok(entry) => entry,
                // Unreadable folder or a metadata read failure: count and move on.
                Err(_) => {
                    out.skipped_items += 1;
                    continue;
                }
            };

            if entry.file_type().is_dir() {
                folders_visited += 1;
                if last_emit.elapsed() >= PROGRESS_INTERVAL {
                    progress.emit(ScanProgress {
                        files_seen,
                        folders_visited,
                    phase,
                    });
                    last_emit = Instant::now();
                }
                continue;
            }

            if !entry.file_type().is_file() {
                continue;
            }

            let file_name = entry.file_name().to_string_lossy().to_string();
            let kind = match classify(&file_name) {
                Some(kind) => kind,
                None => continue,
            };

            let metadata = match entry.metadata() {
                Ok(metadata) => metadata,
                Err(_) => {
                    out.skipped_items += 1;
                    continue;
                }
            };

            let path = entry.path();
            let folder = path
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let ext = extension_of(&file_name).unwrap_or_default().to_lowercase();
            let modified = crate::model::to_rfc3339(
                metadata
                    .modified()
                    .unwrap_or(std::time::UNIX_EPOCH),
            );
            let size_bytes = metadata.len();

            let file_entry = FileEntry {
                name: file_name.clone(),
                path: path.to_string_lossy().to_string(),
                folder,
                ext,
                kind,
                modified_iso: modified.clone(),
                size_bytes,
                is_newest: false,
                source: None,
            };

            let key = name_key(stem_of(&file_name), noise);
            files_seen += 1;

            if key.is_empty() {
                out.unparsed.push(UnparsedFile {
                    name: file_entry.name,
                    path: file_entry.path,
                    folder: file_entry.folder,
                    ext: file_entry.ext,
                    kind: file_entry.kind,
                    modified_iso: modified,
                    size_bytes,
                });
            } else {
                out.files.push(ScannedFile {
                    entry: file_entry,
                    key,
                });
            }

            if last_emit.elapsed() >= PROGRESS_INTERVAL {
                progress.emit(ScanProgress {
                    files_seen,
                    folders_visited,
                phase,
                });
                last_emit = Instant::now();
            }
        }
    }

    progress.emit(ScanProgress {
        files_seen,
        folders_visited,
    phase,
    });

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder(Mutex<Vec<ScanProgress>>);

    impl ProgressSink for Recorder {
        fn emit(&self, progress: ScanProgress) {
            self.0.lock().unwrap().push(progress);
        }
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("nametwin-scan-{tag}-{unique}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Writes `path.join(name)`, creating every parent directory first.
    fn write(path: &Path, name: &str) {
        let full = path.join(name);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(full, b"x").unwrap();
    }

    #[test]
    fn finds_files_across_two_folders() {
        let root = temp_dir("two-folders");
        let a = root.join("a");
        let b = root.join("b");
        write(&a, "Rey, Martin.xlsx");
        write(&b, "Martin Rey.docx");

        let out = scan_folders(
            &[a.to_string_lossy().to_string(), b.to_string_lossy().to_string()],
            &NoiseWords::defaults(),
            &CancelToken::new(),
            &NullProgress,
        );

        assert_eq!(out.files.len(), 2);
        assert!(out
            .files
            .iter()
            .all(|f| f.key == "martin rey"));
        assert!(out.unparsed.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn skips_lock_files_system_dirs_and_unsupported_types() {
        let root = temp_dir("skips");
        write(&root, "~$Rey, Martin.xlsx");
        write(&root, "Rey, Martin.xlsx");
        write(&root, "notes.txt");
        write(&root, "photo.png");
        write(&root.join("$RECYCLE.BIN"), "Martin Rey.docx");
        write(&root.join("System Volume Information"), "Martin Rey.docx");
        write(&root.join("nested"), "martin_rey.xls");

        let out = scan_folders(
            &[root.to_string_lossy().to_string()],
            &NoiseWords::defaults(),
            &CancelToken::new(),
            &NullProgress,
        );

        let names: Vec<&str> = out.files.iter().map(|f| f.entry.name.as_str()).collect();
        assert!(names.contains(&"Rey, Martin.xlsx"));
        assert!(names.contains(&"martin_rey.xls"));
        assert!(!names.contains(&"~$Rey, Martin.xlsx"));
        assert!(!names.contains(&"notes.txt"));
        assert_eq!(out.files.len(), 2);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn routes_empty_keys_to_unparsed() {
        let root = temp_dir("unparsed");
        write(&root, "Service Record 2020.xlsx");
        write(&root, "Rey, Martin.docx");

        let out = scan_folders(
            &[root.to_string_lossy().to_string()],
            &NoiseWords::defaults(),
            &CancelToken::new(),
            &NullProgress,
        );

        assert_eq!(out.files.len(), 1);
        assert_eq!(out.unparsed.len(), 1);
        assert_eq!(out.unparsed[0].name, "Service Record 2020.xlsx");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_root_is_counted_as_skipped() {
        let out = scan_folders(
            &["C:\\definitely\\not\\here".to_string()],
            &NoiseWords::defaults(),
            &CancelToken::new(),
            &NullProgress,
        );
        assert_eq!(out.skipped_items, 1);
        assert!(out.files.is_empty());
    }

    #[test]
    fn cancellation_stops_the_walk_early() {
        let root = temp_dir("cancel");
        for i in 0..50 {
            write(&root, &format!("Person Number {i}.docx"));
        }

        let cancel = CancelToken::new();
        cancel.cancel();

        let out = scan_folders(
            &[root.to_string_lossy().to_string()],
            &NoiseWords::defaults(),
            &cancel,
            &NullProgress,
        );

        assert!(out.files.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn emits_progress_including_a_final_event() {
        let root = temp_dir("progress");
        for i in 0..20 {
            write(&root, &format!("Person{i}.docx"));
        }
        let recorder = Recorder::default();

        scan_folders(
            &[root.to_string_lossy().to_string()],
            &NoiseWords::defaults(),
            &CancelToken::new(),
            &recorder,
        );

        let events = recorder.0.lock().unwrap();
        assert!(!events.is_empty());
        assert_eq!(events.last().unwrap().files_seen, 20);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scanning_is_deterministic() {
        let root = temp_dir("deterministic");
        for name in [
            "Rey, Martin.xlsx",
            "martin_rey.docx",
            "Alvarez, Sofia.xls",
            "sofia alvarez final.doc",
        ] {
            write(&root, name);
        }

        let first = scan_folders(
            &[root.to_string_lossy().to_string()],
            &NoiseWords::defaults(),
            &CancelToken::new(),
            &NullProgress,
        );
        let second = scan_folders(
            &[root.to_string_lossy().to_string()],
            &NoiseWords::defaults(),
            &CancelToken::new(),
            &NullProgress,
        );

        let names = |o: &ScanOutput| -> Vec<String> {
            let mut v: Vec<String> = o.files.iter().map(|f| f.entry.name.clone()).collect();
            v.sort();
            v
        };
        assert_eq!(names(&first), names(&second));

        let _ = std::fs::remove_dir_all(&root);
    }
}
