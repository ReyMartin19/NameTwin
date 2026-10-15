pub mod batch;
pub mod export;
pub mod grouping;
pub mod model;
pub mod normalize;
pub mod scan;
pub mod settings;

use std::path::Path;
use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, State};

use model::{ScanProgress, ScanResult};
use normalize::NoiseWords;
use scan::{CancelToken, ProgressSink};
use settings::Settings;

/// Event name for scan progress updates.
pub const SCAN_PROGRESS_EVENT: &str = "scan-progress";

pub use model::{FileEntry, FileKind, Group, UnparsedFile};
pub use normalize::name_key;
pub use normalize::DEFAULT_NOISE_WORDS;

/// Runs a full scan: walks the folders, then groups the results.
///
/// This is the entry point used by the Tauri command and by the integration
/// tests; it performs no Tauri work itself.
pub fn run_scan(
    roots: &[String],
    noise: NoiseWords,
    fuzzy: bool,
    cancel: &CancelToken,
    progress: &dyn ProgressSink,
) -> ScanResult {
    let out = scan::scan_folders(roots, &noise, cancel, progress);
    grouping::build_result(out, fuzzy)
}

/// Shared, mutable scan state: the cancellation flag and a guard that keeps
/// only one scan running at a time.
#[derive(Default)]
pub struct ScanState {
    cancel: Mutex<Option<CancelToken>>,
    running: Mutex<bool>,
}

impl ScanState {
    fn begin(&self) -> Result<CancelToken, String> {
        let mut running = self.running.lock().map_err(|_| "scan state poisoned")?;
        if *running {
            return Err("a scan is already running".to_string());
        }
        *running = true;
        drop(running);

        let token = CancelToken::new();
        let mut slot = self.cancel.lock().map_err(|_| "scan state poisoned")?;
        *slot = Some(token.clone());
        Ok(token)
    }

    fn finish(&self) {
        if let Ok(mut running) = self.running.lock() {
            *running = false;
        }
        if let Ok(mut slot) = self.cancel.lock() {
            *slot = None;
        }
    }
}

/// Emits progress events to the webview.
struct TauriProgress(AppHandle);

impl ProgressSink for TauriProgress {
    fn emit(&self, progress: ScanProgress) {
        // A failure here must never abort a scan that is otherwise fine.
        let _ = self.0.emit(SCAN_PROGRESS_EVENT, progress);
    }
}

/// Scans the given folders and returns the grouped result.
///
/// Runs on a blocking worker thread so the UI stays responsive, emitting
/// `scan-progress` events at most roughly ten times per second.
#[tauri::command]
async fn scan_folders(
    app: AppHandle,
    state: State<'_, ScanState>,
    paths: Vec<String>,
    noise_words: Vec<String>,
    fuzzy: bool,
) -> Result<ScanResult, String> {
    let token = state.begin()?;

    let noise = if noise_words.is_empty() {
        NoiseWords::defaults()
    } else {
        NoiseWords::new(noise_words)
    };

    let outcome = tauri::async_runtime::spawn_blocking(move || {
        run_scan(&paths, noise, fuzzy, &token, &TauriProgress(app))
    })
    .await;

    state.finish();

    outcome.map_err(|e| format!("scan task failed: {e}"))
}

/// Stops a running scan. Returns `true` if a scan was actually cancelled.
#[tauri::command]
fn cancel_scan(state: State<'_, ScanState>) -> Result<bool, String> {
    let slot = state.cancel.lock().map_err(|_| "scan state poisoned")?;
    match slot.as_ref() {
        Some(token) => {
            token.cancel();
            Ok(true)
        }
        None => Ok(false),
    }
}

/// Compares a new batch of files against an already-cleaned main folder.
///
/// Runs on a blocking worker thread like the duplicate finder, so the UI stays
/// responsive, and emits `scan-progress` with a phase so the UI can say which
/// side is being scanned. Input problems are returned before any walking
/// starts, so they surface as a banner rather than an empty result.
#[tauri::command]
async fn check_batch(
    app: AppHandle,
    state: State<'_, ScanState>,
    main_folder: String,
    batch_folders: Vec<String>,
    noise_words: Vec<String>,
    fuzzy: bool,
) -> Result<model::BatchResult, String> {
    let token = state.begin()?;

    let noise = if noise_words.is_empty() {
        NoiseWords::defaults()
    } else {
        NoiseWords::new(noise_words)
    };

    let outcome = tauri::async_runtime::spawn_blocking(move || {
        batch::run_check(
            &main_folder,
            &batch_folders,
            noise,
            fuzzy,
            &token,
            &TauriProgress(app),
        )
    })
    .await;

    state.finish();

    outcome.map_err(|e| format!("batch task failed: {e}"))?
}

/// Writes the whole scan result to `save_path` as UTF-8 CSV with a BOM.
#[tauri::command]
fn export_csv(result: ScanResult, save_path: String) -> Result<(), String> {
    export::write_csv(&result, Path::new(&save_path), export::local_offset())
}

/// Writes a whole batch result to `save_path` as UTF-8 CSV with a BOM.
#[tauri::command]
fn export_batch_csv(result: model::BatchResult, save_path: String) -> Result<(), String> {
    export::write_batch_csv(&result, Path::new(&save_path), export::local_offset())
}

/// Loads the persisted user preferences.
#[tauri::command]
fn load_settings(app: AppHandle) -> Result<Settings, String> {
    Ok(Settings::load(&app_data_dir(&app)))
}

/// Persists the user preferences, ignoring individual fields that are absent.
#[tauri::command]
fn save_settings(app: AppHandle, settings: Settings) -> Result<(), String> {
    settings.save(&app_data_dir(&app))
}

/// The per-user application data directory for NameTwin.
fn app_data_dir(app: &AppHandle) -> std::path::PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("NameTwin"))
}

/// Opens a file with the default associated application.
#[tauri::command]
fn open_file(app: AppHandle, path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| e.to_string())
}

/// Reveals a file in Windows Explorer with it selected.
#[tauri::command]
fn show_in_folder(app: AppHandle, path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;

    let normalized = normalize_shell_path(&path);

    // Preferred route: the opener plugin's native shell API
    // (`SHOpenFolderAndSelectItems`), which needs no argument escaping.
    if let Err(plugin_error) = app.opener().reveal_item_in_dir(&normalized) {
        return reveal_with_explorer(&normalized).map_err(|fallback_error| {
            format!(
                "could not reveal {normalized}: {plugin_error}; explorer fallback failed: {fallback_error}"
            )
        });
    }

    Ok(())
}

/// Normalises a path for the Windows shell APIs.
///
/// - forward slashes become backslashes;
/// - a verbatim `\\?\` prefix is removed, which Explorer does not accept;
/// - a verbatim UNC path is rewritten back to plain `\\server\share` form
///   instead of being stripped, so the share stays reachable.
fn normalize_shell_path(path: &str) -> String {
    let normalized = path.replace('/', "\\");

    if let Some(rest) = strip_prefix_ignore_ascii_case(&normalized, r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    if let Some(rest) = strip_prefix_ignore_ascii_case(&normalized, r"\\?\") {
        return rest.to_string();
    }

    normalized
}

/// Removes `prefix` from the front of `text`, ignoring ASCII case.
///
/// Compares bytes, which is safe here because every prefix passed in is ASCII:
/// a byte match guarantees the cut lands on a character boundary.
fn strip_prefix_ignore_ascii_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    if text.len() >= prefix.len()
        && text.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
    {
        Some(&text[prefix.len()..])
    } else {
        None
    }
}

/// Fallback reveal via `explorer.exe /select,`.
///
/// Uses `raw_arg` so the switch reaches Explorer verbatim. The regular `arg`
/// API applies Windows argument escaping, which wraps the whole string in
/// quotes and escapes the embedded ones; Explorer then fails to parse `/select`
/// and silently opens its default location instead.
fn reveal_with_explorer(path: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    // CREATE_NO_WINDOW so no console flashes up.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    Command::new("explorer.exe")
        .raw_arg(format!(r#"/select,"{path}""#))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(ScanState::default())
        .invoke_handler(tauri::generate_handler![
            scan_folders,
            check_batch,
            cancel_scan,
            open_file,
            show_in_folder,
            load_settings,
            save_settings,
            export_csv,
            export_batch_csv
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::normalize_shell_path;

    #[test]
    fn leaves_a_plain_windows_path_untouched() {
        assert_eq!(
            normalize_shell_path(r"C:\test\folder1\file.xlsx"),
            r"C:\test\folder1\file.xlsx"
        );
    }

    #[test]
    fn converts_forward_slashes() {
        assert_eq!(
            normalize_shell_path("C:/test/folder1/file.xlsx"),
            r"C:\test\folder1\file.xlsx"
        );
    }

    #[test]
    fn keeps_spaces_and_commas() {
        assert_eq!(
            normalize_shell_path(r"C:\test\folder1\Rey, Martin.xlsx"),
            r"C:\test\folder1\Rey, Martin.xlsx"
        );
        assert_eq!(
            normalize_shell_path("C:/test/folder1/Rey, Martin.xlsx"),
            r"C:\test\folder1\Rey, Martin.xlsx"
        );
    }

    #[test]
    fn strips_the_verbatim_long_path_prefix() {
        assert_eq!(
            normalize_shell_path(r"\\?\C:\test\folder1\file.xlsx"),
            r"C:\test\folder1\file.xlsx"
        );
    }

    #[test]
    fn rewrites_verbatim_unc_paths_back_to_plain_unc_form() {
        assert_eq!(
            normalize_shell_path(r"\\?\UNC\server\share\file.xlsx"),
            r"\\server\share\file.xlsx"
        );
    }

    #[test]
    fn normalises_a_verbatim_unc_path_with_mixed_separators() {
        assert_eq!(
            normalize_shell_path(r"\\?\UNC/server/share/folder1/Rey, Martin.xlsx"),
            r"\\server\share\folder1\Rey, Martin.xlsx"
        );
    }

    #[test]
    fn leaves_an_ordinary_unc_path_alone() {
        assert_eq!(
            normalize_shell_path(r"\\server\share\file.xlsx"),
            r"\\server\share\file.xlsx"
        );
    }

    #[test]
    fn matches_the_verbatim_prefix_ignoring_case() {
        assert_eq!(
            normalize_shell_path(r"\\?\unc\server\share\file.xlsx"),
            r"\\server\share\file.xlsx"
        );
        assert_eq!(
            normalize_shell_path(r"\\?\c:\test\file.xlsx"),
            r"c:\test\file.xlsx"
        );
    }

    #[test]
    fn handles_non_ascii_characters_where_a_prefix_is_inspected() {
        // A naive byte slice would risk cutting a multi-byte character here.
        assert_eq!(
            normalize_shell_path(r"\\é\share\file.xlsx"),
            r"\\é\share\file.xlsx"
        );
    }
}
