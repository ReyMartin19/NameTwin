pub mod batch;
pub mod export;
pub mod grouping;
pub mod model;
pub mod normalize;
pub mod rename;
pub mod rename_apply;
pub mod scan;
pub mod settings;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter, Manager, State};

use model::{ScanProgress, ScanResult};
use normalize::NoiseWords;
use rename::{ExistingFile, RenamePlan, RenameRules, RenameSource};
use rename_apply::{JournalPhase, RenameHistory};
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

/// Shared state for rename apply (separate from scan so they don't block each other).
#[derive(Default)]
pub struct RenameState {
    cancel: Mutex<Option<CancelToken>>,
    running: Mutex<bool>,
}

impl RenameState {
    fn begin(&self) -> Result<CancelToken, String> {
        let mut running = self.running.lock().map_err(|_| "rename state poisoned")?;
        if *running {
            return Err("a rename is already running".to_string());
        }
        *running = true;
        drop(running);
        let token = CancelToken::new();
        let mut slot = self.cancel.lock().map_err(|_| "rename state poisoned")?;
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

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RenameCsvRow {
    status: String,
    old_name: String,
    new_name: String,
    folder: String,
    reason: String,
}

/// Writes a rename preview to CSV (UTF-8 BOM) for review.
#[tauri::command]
fn export_rename_csv(rows: Vec<RenameCsvRow>, save_path: String) -> Result<(), String> {
    let mut out = String::from("\u{FEFF}Status,Old name,New name,Folder,Reason\r\n");
    fn esc(v: &str) -> String {
        if v.contains(',') || v.contains('"') || v.contains('\n') || v.contains('\r') {
            format!("\"{}\"", v.replace('"', "\"\""))
        } else {
            v.to_string()
        }
    }
    for r in rows {
        out.push_str(&esc(&r.status));
        out.push(',');
        out.push_str(&esc(&r.old_name));
        out.push(',');
        out.push_str(&esc(&r.new_name));
        out.push(',');
        out.push_str(&esc(&r.folder));
        out.push(',');
        out.push_str(&esc(&r.reason));
        out.push_str("\r\n");
    }
    std::fs::write(Path::new(&save_path), out)
        .map_err(|e| format!("Could not write CSV {}: {e}", save_path))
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

fn rename_journals_dir(app: &AppHandle) -> PathBuf {
    app_data_dir(app).join("rename-journals")
}

fn ensure_rename_journals_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = rename_journals_dir(app);
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("could not create rename journal directory: {error}"))?;
    Ok(dir)
}

fn new_journal_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = ensure_rename_journals_dir(app)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let pid = std::process::id();
    for attempt in 0u32..100 {
        let name = if attempt == 0 {
            format!("nametwin-rename-{now}-{pid}.jsonl")
        } else {
            format!("nametwin-rename-{now}-{pid}-{attempt}.jsonl")
        };
        let path = dir.join(name);
        if !path.exists() {
            return Ok(path);
        }
    }
    Err("Could not allocate a unique rename journal path.".to_string())
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RenameApplyResult {
    journal_path: String,
    phase: JournalPhase,
    renamed: usize,
    failed: usize,
    skipped: usize,
    failures: Vec<rename_apply::ApplyFailure>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct JournalSummary {
    path: String,
    phase: JournalPhase,
    renamed: usize,
    failed: usize,
    skipped: usize,
    failures: Vec<rename_apply::ApplyFailure>,
    interrupted: bool,
    folders: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct LeftoverTempFile {
    path: String,
    folder: String,
    original_name: Option<String>,
    original_path: Option<String>,
    journal_path: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct UnreadableJournal {
    path: String,
    file_name: String,
    reason: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RenameRecoveryInfo {
    interrupted: Vec<JournalSummary>,
    leftover_temp_files: Vec<LeftoverTempFile>,
    unreadable_journals: Vec<UnreadableJournal>,
    history: Vec<JournalSummary>,
}

fn summarize_journal(path: &Path) -> Result<JournalSummary, String> {
    let history = rename_apply::journal_history(path)?;
    let interrupted = matches!(
        history.phase,
        JournalPhase::Applying | JournalPhase::Recovering | JournalPhase::Undoing
    );
    let mut folders: Vec<String> = history
        .execution
        .files
        .iter()
        .map(|file| {
            Path::new(&file.original_path)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
        .filter(|s| !s.is_empty())
        .collect();
    folders.sort();
    folders.dedup();
    Ok(JournalSummary {
        path: path.to_string_lossy().into_owned(),
        phase: history.phase,
        renamed: history.renamed,
        failed: history.failed,
        skipped: history.skipped,
        failures: history.failures,
        interrupted,
        folders,
    })
}

fn prune_journal_history(dir: &Path, keep: usize) -> Result<(), String> {
    let mut journals = rename_apply::list_journal_files(dir)?;
    // newest last by filename (timestamp-based name)
    journals.sort();
    if journals.len() <= keep {
        return Ok(());
    }
    let to_consider = journals.len() - keep;
    for path in journals.into_iter().take(to_consider) {
        // delete_journal enforces "only when it allows it"
        let _ = rename_apply::delete_journal(&path);
    }
    Ok(())
}

fn collect_recovery_info_from_dir(dir: &Path) -> Result<RenameRecoveryInfo, String> {
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("could not create rename journal directory: {error}"))?;
    // Keep history bounded (only deletable journals will be removed).
    let _ = prune_journal_history(dir, 50);

    let mut interrupted = Vec::new();
    let mut history = Vec::new();
    let mut unreadable_journals = Vec::new();
    let mut folders: Vec<String> = Vec::new();
    for path in rename_apply::list_journal_files(dir)? {
        match summarize_journal(&path) {
            Ok(summary) => {
                folders.extend(summary.folders.clone());
                if summary.interrupted {
                    interrupted.push(summary.clone());
                }
                history.push(summary);
            }
            Err(reason) => {
                let file_name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                unreadable_journals.push(UnreadableJournal {
                    path: path.to_string_lossy().into_owned(),
                    file_name,
                    reason,
                });
            }
        }
    }
    // newest first for display
    history.sort_by(|a, b| b.path.cmp(&a.path));
    interrupted.sort_by(|a, b| b.path.cmp(&a.path));
    unreadable_journals.sort_by(|a, b| b.path.cmp(&a.path));

    folders.sort();
    folders.dedup();

    // Scan leftover temp files in folders recorded in journals.
    let mut leftover_temp_files = Vec::new();
    let mut seen_temp: std::collections::HashSet<String> = std::collections::HashSet::new();
    for folder in &folders {
        let folder_path = Path::new(folder);
        if !folder_path.exists() {
            continue;
        }
        let temps = rename_apply::scan_leftover_temp_files(folder_path)?;
        for temp in temps {
            let temp_str = temp.to_string_lossy().into_owned();
            let key = temp_str.to_ascii_lowercase();
            if !seen_temp.insert(key) {
                continue;
            }
            // Try to associate with a journal/history entry.
            let mut original_name = None;
            let mut original_path = None;
            let mut journal_path = None;
            'outer: for summary in history.iter() {
                if let Ok(h) = rename_apply::journal_history(Path::new(&summary.path)) {
                    for step in &h.execution.steps {
                        if step.uses_temporary_name && step.to_path == temp_str {
                            let file = &h.execution.files[step.file_index];
                            let name = Path::new(&file.original_path)
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned());
                            original_name = name;
                            original_path = Some(file.original_path.clone());
                            journal_path = Some(summary.path.clone());
                            break 'outer;
                        }
                        if step.from_path == temp_str {
                            let file = &h.execution.files[step.file_index];
                            let name = Path::new(&file.original_path)
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned());
                            original_name = name;
                            original_path = Some(file.original_path.clone());
                            journal_path = Some(summary.path.clone());
                            break 'outer;
                        }
                    }
                }
            }
            leftover_temp_files.push(LeftoverTempFile {
                path: temp_str,
                folder: folder.clone(),
                original_name,
                original_path,
                journal_path,
            });
        }
    }

    Ok(RenameRecoveryInfo {
        interrupted,
        leftover_temp_files,
        unreadable_journals,
        history,
    })
}

fn collect_recovery_info(app: &AppHandle) -> Result<RenameRecoveryInfo, String> {
    let dir = ensure_rename_journals_dir(app)?;
    collect_recovery_info_from_dir(&dir)
}

// ---------- Rename commands ----------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RenameListItem {
    path: String,
    folder: String,
    name: String,
    size_bytes: u64,
    modified_unix_ms: u64,
}

fn is_hidden_or_system(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
        let attrs = metadata.file_attributes();
        return attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0;
    }
    #[cfg(not(windows))]
    {
        let _ = metadata;
        false
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RenameListResult {
    files: Vec<RenameListItem>,
    skipped_unsupported: usize,
}

fn walk_rename_files(
    dir: &Path,
    include_subfolders: bool,
    office_only: bool,
    out: &mut Vec<RenameListItem>,
    skipped_unsupported: &mut usize,
) -> Result<(), String> {
    let entries = std::fs::read_dir(dir)
        .map_err(|error| format!("Could not read folder {}: {error}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("Could not read folder entry: {error}"))?;
        let path = entry.path();
        let metadata = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if is_hidden_or_system(&metadata) {
            continue;
        }
        if metadata.is_dir() {
            if include_subfolders {
                walk_rename_files(&path, include_subfolders, office_only, out, skipped_unsupported)?;
            }
        } else if metadata.is_file() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if office_only && model::classify(&name).is_none() {
                *skipped_unsupported += 1;
                continue;
            }
            let folder = dir.to_string_lossy().into_owned();
            let modified_unix_ms = metadata
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            out.push(RenameListItem {
                path: path.to_string_lossy().into_owned(),
                folder,
                name,
                size_bytes: metadata.len(),
                modified_unix_ms,
            });
        }
    }
    Ok(())
}

#[tauri::command]
async fn rename_list_files(
    paths: Vec<String>,
    include_subfolders: Option<bool>,
    file_types: Option<String>,
) -> Result<RenameListResult, String> {
    let include_subfolders = include_subfolders.unwrap_or(false);
    let office_only = match file_types.as_deref() {
        Some("all") => false,
        _ => true, // default Excel/Word
    };
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = Vec::new();
        let mut skipped_unsupported = 0usize;
        let mut seen = std::collections::HashSet::new();
        for path in paths {
            let p = PathBuf::from(&path);
            if !p.exists() {
                return Err(format!("Folder not found: {path}"));
            }
            if !p.is_dir() {
                return Err(format!("Not a folder: {path}"));
            }
            // avoid duplicate roots
            let key = path.to_ascii_lowercase();
            if !seen.insert(key) {
                continue;
            }
            walk_rename_files(&p, include_subfolders, office_only, &mut out, &mut skipped_unsupported)?;
        }
        out.sort_by(|a, b| a.path.to_ascii_lowercase().cmp(&b.path.to_ascii_lowercase()));
        Ok(RenameListResult {
            files: out,
            skipped_unsupported,
        })
    })
    .await
    .map_err(|e| format!("rename list task failed: {e}"))?
}

#[tauri::command]
fn rename_plan(
    files: Vec<RenameSource>,
    existing_files: Vec<ExistingFile>,
    rules: RenameRules,
) -> RenamePlan {
    rename::plan_renames(&files, &existing_files, &rules)
}

#[tauri::command]
fn rename_recheck(plan: rename_apply::ExecutionPlan) -> Result<(), String> {
    rename_apply::recheck_plan(&plan)
}

#[tauri::command]
fn rename_build_execution_plan(
    plan: RenamePlan,
    existing_files: Vec<ExistingFile>,
) -> Result<rename_apply::ExecutionPlan, String> {
    rename_apply::build_execution_plan(&plan, &existing_files)
}

#[tauri::command]
async fn rename_apply(
    app: AppHandle,
    state: State<'_, RenameState>,
    plan: rename_apply::ExecutionPlan,
) -> Result<RenameApplyResult, String> {
    let token = state.begin()?;
    let journal_path = new_journal_path(&app)?;
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        rename_apply::apply_plan(&plan, &journal_path, &token).map(|outcome| (journal_path, outcome))
    })
    .await
    .map_err(|e| {
        state.finish();
        format!("rename task failed: {e}")
    })?;
    state.finish();
    let (journal_path, outcome) = outcome?;
    // prune history (keeps last 50; only deletes when allowed)
    let _ = prune_journal_history(&rename_journals_dir(&app), 50);
    Ok(RenameApplyResult {
        journal_path: journal_path.to_string_lossy().into_owned(),
        phase: outcome.phase,
        renamed: outcome.renamed,
        failed: outcome.failed,
        skipped: outcome.skipped,
        failures: outcome.failures,
    })
}

#[tauri::command]
fn rename_cancel(state: State<'_, RenameState>) -> Result<bool, String> {
    let slot = state.cancel.lock().map_err(|_| "rename state poisoned")?;
    match slot.as_ref() {
        Some(token) => {
            token.cancel();
            Ok(true)
        }
        None => Ok(false),
    }
}

#[tauri::command]
fn rename_recovery_info(app: AppHandle) -> Result<RenameRecoveryInfo, String> {
    collect_recovery_info(&app)
}

#[tauri::command]
fn rename_recover(journal_path: String) -> Result<JournalPhase, String> {
    rename_apply::recover(Path::new(&journal_path))
}

#[tauri::command]
fn rename_undo(journal_path: String) -> Result<(), String> {
    rename_apply::undo(Path::new(&journal_path))
}

#[tauri::command]
fn rename_delete_journal(journal_path: String) -> Result<(), String> {
    rename_apply::delete_journal(Path::new(&journal_path))
}

#[tauri::command]
fn rename_journal_history(journal_path: String) -> Result<RenameHistory, String> {
    rename_apply::journal_history(Path::new(&journal_path))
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
        .manage(RenameState::default())
        .invoke_handler(tauri::generate_handler![
            scan_folders,
            check_batch,
            cancel_scan,
            open_file,
            show_in_folder,
            load_settings,
            save_settings,
            export_csv,
            export_batch_csv,
            export_rename_csv,
            rename_list_files,
            rename_plan,
            rename_recheck,
            rename_build_execution_plan,
            rename_apply,
            rename_cancel,
            rename_recovery_info,
            rename_recover,
            rename_undo,
            rename_delete_journal,
            rename_journal_history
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


#[cfg(test)]
mod rename_command_tests {
    use super::*;
    use crate::rename::{ExistingFile, PlanStatus, RenameRule, RenameRules, RenameSource};
    use crate::rename_apply::{self};
    use std::fs;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Tmp(std::path::PathBuf);
    impl Tmp {
        fn new(name: &str) -> Self {
            let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let dir = std::env::temp_dir().join(format!("nametwin-cmd-{name}-{nanos}"));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn path(&self) -> &Path { &self.0 }
    }
    impl Drop for Tmp {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    fn write(p: &Path, name: &str) { fs::write(p.join(name), b"x").unwrap(); }
    fn src(dir: &Path, name: &str) -> RenameSource {
        let m = fs::metadata(dir.join(name)).unwrap();
        let ms = m.modified().unwrap().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
        RenameSource { path: dir.join(name).to_string_lossy().into_owned(), folder: dir.to_string_lossy().into_owned(), name: name.to_string(), size_bytes: m.len(), modified_unix_ms: ms }
    }
    fn existing(dir: &Path, name: &str) -> ExistingFile {
        ExistingFile { path: dir.join(name).to_string_lossy().into_owned(), folder: dir.to_string_lossy().into_owned(), name: name.to_string() }
    }
    fn write_interrupted_fixture(
        journal_dir: &Path,
        work: &Path,
        journal_name: &str,
        file_name: &str,
    ) -> (std::path::PathBuf, std::path::PathBuf) {
        fs::create_dir_all(journal_dir).unwrap();
        fs::create_dir_all(work).unwrap();
        let temp = work.join(".nametwin-tmp-deadbeef.tmp");
        fs::write(&temp, b"partial").unwrap();
        let original = work.join(file_name);
        let target = work.join(file_name.to_ascii_uppercase());
        let jpath = journal_dir.join(journal_name);
        let original_path = original.to_string_lossy().into_owned();
        let target_path = target.to_string_lossy().into_owned();
        let temp_path = temp.to_string_lossy().into_owned();
        let execution = rename_apply::ExecutionPlan {
            files: vec![rename_apply::PlannedFileMove {
                original_path: original_path.clone(),
                target_path: target_path.clone(),
                size_bytes: 7,
                modified_unix_ms: 0,
            }],
            steps: vec![
                rename_apply::ExecutionStep {
                    file_index: 0,
                    from_path: original_path,
                    to_path: temp_path.clone(),
                    uses_temporary_name: true,
                },
                rename_apply::ExecutionStep {
                    file_index: 0,
                    from_path: temp_path,
                    to_path: target_path,
                    uses_temporary_name: false,
                },
            ],
        };
        rename_apply::write_interrupted_journal_for_test(&execution, &jpath).unwrap();
        (jpath, temp)
    }

    #[test]
    fn rename_list_files_respects_office_default_and_subfolder_switch() {
        let dir = Tmp::new("list");
        write(dir.path(), "a.xlsx");
        write(dir.path(), "note.txt");
        let sub = dir.path().join("sub");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("b.docx"), b"x").unwrap();

        let mut out = Vec::new();
        let mut skipped = 0usize;
        walk_rename_files(dir.path(), false, true, &mut out, &mut skipped).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "a.xlsx");
        assert_eq!(skipped, 1, ".txt should be skipped as unsupported in default scope");

        let mut out2 = Vec::new();
        let mut skipped2 = 0usize;
        walk_rename_files(dir.path(), true, false, &mut out2, &mut skipped2).unwrap();
        let names: Vec<_> = out2.iter().map(|f| f.name.clone()).collect();
        assert!(names.contains(&"a.xlsx".to_string()));
        assert!(names.contains(&"note.txt".to_string()));
        assert!(names.contains(&"b.docx".to_string()));
        assert_eq!(skipped2, 0);
    }

    #[test]
    fn only_will_change_rows_reach_execution() {
        let dir = Tmp::new("willchange");
        write(dir.path(), "keep.txt");
        write(dir.path(), "change_me.xlsx");
        let files = vec![src(dir.path(), "keep.txt"), src(dir.path(), "change_me.xlsx")];
        let existing = vec![existing(dir.path(), "keep.txt"), existing(dir.path(), "change_me.xlsx")];
        let rules = RenameRules {
            rules: vec![RenameRule { enabled: true, operation: crate::rename::RenameOperation::ChangeCase { mode: crate::rename::CaseMode::Uppercase } }],
            ..RenameRules::default()
        };
        let plan = crate::rename::plan_renames(&files, &existing, &rules);
        let will_paths: std::collections::HashSet<String> = plan.rows.iter().filter(|r| r.status == PlanStatus::WillChange).map(|r| r.path.to_ascii_lowercase()).collect();
        let non_will_paths: std::collections::HashSet<String> = plan.rows.iter().filter(|r| r.status != PlanStatus::WillChange).map(|r| r.path.to_ascii_lowercase()).collect();
        assert!(!will_paths.is_empty(), "expected at least one will-change row");
        // Build execution plan from original plan: only will-change rows become steps/files.
        let exec = rename_apply::build_execution_plan(&plan, &existing).unwrap();
        assert_eq!(exec.files.len(), will_paths.len());
        for f in &exec.files {
            assert!(will_paths.contains(&f.original_path.to_ascii_lowercase()), "non-will-change row reached execution: {}", f.original_path);
            assert!(!non_will_paths.contains(&f.original_path.to_ascii_lowercase()));
        }

        // Simulate user unchecking all will-change rows: no rows should reach execution.
        let mut plan_for_apply = plan.clone();
        for row in &mut plan_for_apply.rows {
            if row.status == PlanStatus::WillChange {
                row.status = PlanStatus::Unchanged;
                row.reason = Some("Excluded by you (not applied).".into());
            }
        }
        plan_for_apply.counts.will_change = 0;
        let exec2 = rename_apply::build_execution_plan(&plan_for_apply, &existing).unwrap();
        assert!(exec2.files.is_empty() && exec2.steps.is_empty(), "unchecked rows must not reach execution");
    }

    #[test]
    fn stale_preview_is_refused_by_recheck() {
        let dir = Tmp::new("stale");
        write(dir.path(), "old.xlsx");
        let files = vec![src(dir.path(), "old.xlsx")];
        let existing = vec![existing(dir.path(), "old.xlsx")];
        let rules = RenameRules { rules: vec![RenameRule { enabled: true, operation: crate::rename::RenameOperation::ChangeCase { mode: crate::rename::CaseMode::Uppercase } }], ..RenameRules::default() };
        let plan = crate::rename::plan_renames(&files, &existing, &rules);
        let exec = rename_apply::build_execution_plan(&plan, &existing).unwrap();
        fs::write(dir.path().join("old.xlsx"), b"changed size").unwrap();
        let err = rename_apply::recheck_plan(&exec).unwrap_err();
        let msg = err.to_lowercase();
        assert!(msg.contains("changed") || msg.contains("size") || msg.contains("modified"), "{err}");
    }

    #[test]
    fn history_pruning_keeps_50_and_only_deletes_allowed() {
        let dir = Tmp::new("prune");
        let journal_dir = dir.path().join("journals");
        fs::create_dir_all(&journal_dir).unwrap();
        // Create real committed journals via the engine (so delete_journal accepts them).
        for i in 0..55 {
            let work = dir.path().join(format!("w{i}"));
            fs::create_dir_all(&work).unwrap();
            let name = format!("file{i}.xlsx");
            fs::write(work.join(&name), b"x").unwrap();
            let files = vec![src(&work, &name)];
            let existing = vec![existing(&work, &name)];
            let rules = RenameRules { rules: vec![RenameRule { enabled: true, operation: crate::rename::RenameOperation::ChangeCase { mode: crate::rename::CaseMode::Uppercase } }], ..RenameRules::default() };
            let plan = crate::rename::plan_renames(&files, &existing, &rules);
            let exec = rename_apply::build_execution_plan(&plan, &existing).unwrap();
            let jpath = journal_dir.join(format!("nametwin-rename-{:03}.jsonl", i));
            let outcome = rename_apply::apply_plan(&exec, &jpath, &crate::CancelToken::new()).unwrap();
            assert_eq!(outcome.phase, rename_apply::JournalPhase::Committed);
        }
        // Add an interrupted journal (not deletable).
        let interrupted = journal_dir.join("nametwin-rename-999.jsonl");
        fs::write(&interrupted, "{\"type\":\"header\",\"phase\":\"applying\",\"created_unix_ms\":0}\n").unwrap();

        prune_journal_history(&journal_dir, 50).unwrap();
        let remaining = rename_apply::list_journal_files(&journal_dir).unwrap();
        assert!(remaining.iter().any(|p| p.file_name().unwrap().to_string_lossy().contains("999")), "interrupted journal must not be deleted");
        assert!(remaining.len() <= 51, "should keep around 50 plus undeletable interrupted; got {}", remaining.len());
    }

    #[test]
    fn recovery_info_lists_interrupted_journal_and_leftover_temp_without_deleting() {
        let dir = Tmp::new("recovery");
        let journal_dir = dir.path().join("journals");
        let work = dir.path().join("work");
        // Simulate a crash mid-apply using the real journal writer: the original
        // file was moved to a temp name and the journal was left as applying.
        let (jpath, temp) = write_interrupted_fixture(
            &journal_dir,
            &work,
            "nametwin-rename-001.jsonl",
            "report.xlsx",
        );

        let summary = summarize_journal(&jpath).unwrap();
        assert!(summary.interrupted, "journal should be considered interrupted, phase={:?}", summary.phase);

        let info = collect_recovery_info_from_dir(&journal_dir).unwrap();
        assert!(info.interrupted.iter().any(|j| j.path.contains("001")), "interrupted journal should be listed: {:?}", info.interrupted.iter().map(|j| (&j.path, format!("{:?}", j.phase))).collect::<Vec<_>>());
        assert!(info.leftover_temp_files.iter().any(|t| t.path == temp.to_string_lossy()), "leftover temp should be reported");
        assert!(temp.exists(), "leftover temp file must never be deleted by scan/recovery info");
        assert!(jpath.exists(), "interrupted journal must never be deleted by scan/recovery info");
        let reported = info.leftover_temp_files.iter().find(|t| t.path == temp.to_string_lossy()).unwrap();
        assert_eq!(reported.original_name.as_deref(), Some("report.xlsx"));
    }

    #[test]
    fn recovery_info_reports_unreadable_journals_without_deleting_them() {
        let dir = Tmp::new("unreadable");
        let journal_dir = dir.path().join("journals");
        let work = dir.path().join("work");
        let (good_journal, temp) = write_interrupted_fixture(
            &journal_dir,
            &work,
            "nametwin-rename-good.jsonl",
            "report.xlsx",
        );

        let corrupt = journal_dir.join("nametwin-rename-corrupt.jsonl");
        fs::write(&corrupt, b"not a rename journal {{{{ garbage").unwrap();
        let empty = journal_dir.join("nametwin-rename-empty.jsonl");
        fs::write(&empty, b"").unwrap();
        let missing_version = journal_dir.join("nametwin-rename-missing-version.jsonl");
        fs::write(
            &missing_version,
            br#"{"execution":{"files":[],"steps":[]},"identities":[]}"#,
        )
        .unwrap();

        let info = collect_recovery_info_from_dir(&journal_dir).unwrap();
        let good_path = good_journal.to_string_lossy();
        assert!(
            info.interrupted.iter().any(|j| j.path == good_path),
            "good interrupted journal should still be listed: {:?}",
            info.interrupted.iter().map(|j| &j.path).collect::<Vec<_>>()
        );
        assert!(info.history.iter().any(|j| j.path == good_path));
        assert_eq!(
            info.unreadable_journals.len(),
            3,
            "all bad journals should be reported: {:?}",
            info.unreadable_journals
                .iter()
                .map(|j| (&j.file_name, &j.reason))
                .collect::<Vec<_>>()
        );

        let corrupt_item = info
            .unreadable_journals
            .iter()
            .find(|j| j.file_name == "nametwin-rename-corrupt.jsonl")
            .expect("corrupt journal reported");
        assert!(
            corrupt_item.reason.to_lowercase().contains("invalid"),
            "{}",
            corrupt_item.reason
        );
        let empty_item = info
            .unreadable_journals
            .iter()
            .find(|j| j.file_name == "nametwin-rename-empty.jsonl")
            .expect("empty journal reported");
        assert!(
            empty_item.reason.to_lowercase().contains("empty"),
            "{}",
            empty_item.reason
        );
        let missing_item = info
            .unreadable_journals
            .iter()
            .find(|j| j.file_name == "nametwin-rename-missing-version.jsonl")
            .expect("journal missing version reported");
        assert!(
            missing_item.reason.contains("version"),
            "{}",
            missing_item.reason
        );

        let files = [
            good_journal.as_path(),
            corrupt.as_path(),
            empty.as_path(),
            missing_version.as_path(),
            temp.as_path(),
        ];
        for path in files {
            assert!(
                path.exists(),
                "recovery scan must not delete {}",
                path.display()
            );
        }

        // Even when history pruning targets every journal, unreadable or active
        // journals must remain untouched on disk.
        prune_journal_history(&journal_dir, 0).unwrap();
        for path in files {
            assert!(
                path.exists(),
                "history pruning must not delete {}",
                path.display()
            );
        }
    }
}
