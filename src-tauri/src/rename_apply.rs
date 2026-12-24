//! Journaled, no-replace application of rename previews.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::rename::{ExistingFile, PlanStatus, RenamePlan};
use crate::scan::CancelToken;

const EXTERNAL_OWNER: usize = usize::MAX;
const JOURNAL_VERSION: u32 = 1;
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JournalPhase {
    Applying,
    Recovering,
    Committed,
    Undoing,
    Undone,
    RolledBack,
    Canceled,
    CompletedWithFailures,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedFileMove {
    pub original_path: String,
    pub target_path: String,
    pub size_bytes: u64,
    pub modified_unix_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionStep {
    pub file_index: usize,
    pub from_path: String,
    pub to_path: String,
    pub uses_temporary_name: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionPlan {
    pub files: Vec<PlannedFileMove>,
    pub steps: Vec<ExecutionStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyFailure {
    pub file_index: usize,
    pub source_path: String,
    pub target_path: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyOutcome {
    pub phase: JournalPhase,
    pub renamed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub failures: Vec<ApplyFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameHistory {
    pub phase: JournalPhase,
    pub execution: ExecutionPlan,
    pub completed_steps: usize,
    pub renamed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub failures: Vec<ApplyFailure>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileIdentity {
    volume_serial: u32,
    file_index: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JournalHeader {
    version: u32,
    execution: ExecutionPlan,
    identities: Vec<Option<FileIdentity>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum MoveDirection {
    Forward,
    Reverse,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "camelCase")]
enum JournalEvent {
    Phase {
        phase: JournalPhase,
    },
    Started {
        step_index: usize,
        direction: MoveDirection,
    },
    Completed {
        step_index: usize,
        direction: MoveDirection,
    },
    Failed {
        step_index: usize,
        direction: MoveDirection,
        message: String,
    },
    FileFailed {
        file_index: usize,
        source_path: String,
        target_path: String,
        message: String,
    },
    Summary {
        phase: JournalPhase,
        renamed: usize,
        failed: usize,
        skipped: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ActiveMove {
    step_index: usize,
    direction: MoveDirection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct JournalState {
    execution: ExecutionPlan,
    identities: Vec<Option<FileIdentity>>,
    phase: JournalPhase,
    completed_steps: HashSet<usize>,
    active_move: Option<ActiveMove>,
    failures: Vec<ApplyFailure>,
    renamed_count: usize,
    failed_count: usize,
    skipped_count: usize,
}

/// Builds an ordered plan, staging cycles and case-only changes through
/// collision-checked temporary names in each source's own directory.
pub fn build_execution_plan(
    preview: &RenamePlan,
    existing_files: &[ExistingFile],
) -> Result<ExecutionPlan, String> {
    if preview
        .rows
        .iter()
        .any(|row| matches!(row.status, PlanStatus::Conflict | PlanStatus::Problem))
    {
        return Err("The preview contains conflicts or invalid names.".to_string());
    }

    let rows: Vec<_> = preview
        .rows
        .iter()
        .filter(|row| row.status == PlanStatus::WillChange)
        .collect();
    let files: Vec<_> = rows
        .iter()
        .map(|row| PlannedFileMove {
            original_path: row.path.clone(),
            target_path: Path::new(&row.folder)
                .join(&row.new_name)
                .to_string_lossy()
                .into_owned(),
            size_bytes: row.size_bytes,
            modified_unix_ms: row.modified_unix_ms,
        })
        .collect();
    if files.is_empty() {
        return Ok(ExecutionPlan {
            files,
            steps: Vec::new(),
        });
    }

    let candidates: HashMap<String, usize> = files
        .iter()
        .enumerate()
        .map(|(index, file)| (normalize_path(&file.original_path), index))
        .collect();
    let mut occupied = HashMap::new();
    let mut reserved: HashSet<String> = files
        .iter()
        .flat_map(|file| [&file.original_path, &file.target_path])
        .map(|path| normalize_path(path))
        .collect();
    for existing in existing_files {
        let key = normalize_path(&existing.path);
        reserved.insert(key.clone());
        occupied.insert(
            key,
            candidates
                .get(&normalize_path(&existing.path))
                .copied()
                .unwrap_or(EXTERNAL_OWNER),
        );
    }

    let mut current_paths: Vec<String> = files
        .iter()
        .map(|file| file.original_path.clone())
        .collect();
    let mut pending = vec![true; files.len()];
    let mut steps = Vec::new();

    for index in 0..files.len() {
        if normalize_path(&files[index].original_path) == normalize_path(&files[index].target_path)
            && files[index].original_path != files[index].target_path
        {
            let temporary =
                unique_temporary_path(Path::new(&files[index].original_path), &mut reserved)?;
            occupied.remove(&normalize_path(&current_paths[index]));
            occupied.insert(normalize_path(&temporary), index);
            steps.push(ExecutionStep {
                file_index: index,
                from_path: current_paths[index].clone(),
                to_path: temporary.clone(),
                uses_temporary_name: true,
            });
            current_paths[index] = temporary;
        }
    }

    while pending.iter().any(|is_pending| *is_pending) {
        let ready = (0..files.len()).find(|&index| {
            if !pending[index] {
                return false;
            }
            match occupied.get(&normalize_path(&files[index].target_path)) {
                None => true,
                Some(owner) => *owner == index,
            }
        });
        if pending.iter().enumerate().any(|(index, is_pending)| {
            *is_pending
                && occupied.get(&normalize_path(&files[index].target_path)) == Some(&EXTERNAL_OWNER)
        }) {
            return Err("A planned target is occupied by a file outside the batch.".to_string());
        }

        if let Some(index) = ready {
            let from_path = current_paths[index].clone();
            let target_path = files[index].target_path.clone();
            let from_key = normalize_path(&from_path);
            let target_key = normalize_path(&target_path);
            if occupied.get(&target_key) == Some(&EXTERNAL_OWNER) {
                return Err("A planned target is occupied by a file outside the batch.".to_string());
            }
            if occupied.get(&from_key) == Some(&index) {
                occupied.remove(&from_key);
            }
            occupied.insert(target_key, index);
            steps.push(ExecutionStep {
                file_index: index,
                from_path,
                to_path: target_path.clone(),
                uses_temporary_name: false,
            });
            current_paths[index] = target_path;
            pending[index] = false;
            continue;
        }

        let index = pending
            .iter()
            .position(|is_pending| *is_pending)
            .expect("at least one pending move remains");
        let temporary = unique_temporary_path(Path::new(&current_paths[index]), &mut reserved)?;
        let from_path = current_paths[index].clone();
        let from_key = normalize_path(&from_path);
        if occupied.get(&from_key) == Some(&index) {
            occupied.remove(&from_key);
        }
        occupied.insert(normalize_path(&temporary), index);
        steps.push(ExecutionStep {
            file_index: index,
            from_path,
            to_path: temporary.clone(),
            uses_temporary_name: true,
        });
        current_paths[index] = temporary;
    }

    Ok(ExecutionPlan { files, steps })
}

fn unique_temporary_path(source: &Path, reserved: &mut HashSet<String>) -> Result<String, String> {
    let parent = source
        .parent()
        .ok_or_else(|| "A rename source has no parent directory.".to_string())?;
    loop {
        let sequence = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!(".nametwin-tmp-{}-{sequence}.tmp", std::process::id());
        let path = parent.join(name);
        let key = normalize_path(&path.to_string_lossy());
        #[cfg(windows)]
        extended_path(&path)?;
        #[cfg(not(windows))]
        if path.to_string_lossy().encode_utf16().count() > 32_766 {
            return Err(
                "The full path is too long to create a safe temporary name in this folder."
                    .to_string(),
            );
        }
        if reserved.contains(&key) || path_exists(&path)? {
            continue;
        }
        reserved.insert(key);
        return Ok(path.to_string_lossy().into_owned());
    }
}

/// Applies a preview plan. The journal is created exclusively and retained
/// after commit/cancel/failure so it can be recovered, inspected, or undone.
pub fn apply_plan(
    execution: &ExecutionPlan,
    journal_path: &Path,
    cancel: &CancelToken,
) -> Result<ApplyOutcome, String> {
    apply_plan_inner(execution, journal_path, cancel, |_| false)
}

#[cfg(test)]
pub(crate) fn write_interrupted_journal_for_test(
    execution: &ExecutionPlan,
    journal_path: &Path,
) -> Result<(), String> {
    let identities = vec![None; execution.files.len()];
    let mut journal = OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(journal_path)
        .map_err(|error| format!("Could not create rename journal: {error}"))?;
    write_header(
        &mut journal,
        &JournalHeader {
            version: JOURNAL_VERSION,
            execution: execution.clone(),
            identities,
        },
    )?;
    append_event(
        &mut journal,
        &JournalEvent::Phase {
            phase: JournalPhase::Applying,
        },
    )
}


fn files_in_transit_after(execution: &ExecutionPlan, completed: usize) -> Vec<usize> {
    let mut current: Vec<String> = execution
        .files
        .iter()
        .map(|file| file.original_path.clone())
        .collect();
    for step in execution.steps.iter().take(completed) {
        current[step.file_index] = step.to_path.clone();
    }
    let mut out = Vec::new();
    for (index, file) in execution.files.iter().enumerate() {
        let cur = normalize_path(&current[index]);
        let orig = normalize_path(&file.original_path);
        let target = normalize_path(&file.target_path);
        let touched = execution
            .steps
            .iter()
            .take(completed)
            .any(|step| step.file_index == index);
        let at_target = cur == target && current[index] == file.target_path;
        let at_original = cur == orig && current[index] == file.original_path && !touched;
        if !at_target && !at_original {
            out.push(index);
        }
    }
    out
}

fn files_in_transit_after_set(execution: &ExecutionPlan, completed: &HashSet<usize>) -> Vec<usize> {
    let mut current: Vec<String> = execution
        .files
        .iter()
        .map(|file| file.original_path.clone())
        .collect();
    for (step_index, step) in execution.steps.iter().enumerate() {
        if completed.contains(&step_index) {
            current[step.file_index] = step.to_path.clone();
        }
    }
    let mut out = Vec::new();
    for (index, file) in execution.files.iter().enumerate() {
        let cur = normalize_path(&current[index]);
        let orig = normalize_path(&file.original_path);
        let target = normalize_path(&file.target_path);
        let touched = execution
            .steps
            .iter()
            .enumerate()
            .any(|(step_index, step)| completed.contains(&step_index) && step.file_index == index);
        let at_target = cur == target && current[index] == file.target_path;
        let at_original = cur == orig && current[index] == file.original_path && !touched;
        if !at_target && !at_original {
            out.push(index);
        }
    }
    out
}

fn step_groups(execution: &ExecutionPlan) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    for step_index in 0..execution.steps.len() {
        current.push(step_index);
        if files_in_transit_after(execution, step_index + 1).is_empty() {
            groups.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    groups
}

fn group_file_indices(execution: &ExecutionPlan, group: &[usize]) -> Vec<usize> {
    let mut indices: Vec<usize> = group
        .iter()
        .map(|&step_index| execution.steps[step_index].file_index)
        .collect();
    indices.sort_unstable();
    indices.dedup();
    indices
}

fn rollback_group_to_boundary(
    journal: &mut File,
    execution: &ExecutionPlan,
    identities: &[Option<FileIdentity>],
    completed_steps: &mut HashSet<usize>,
    group_start: usize,
) -> Result<(), String> {
    loop {
        let Some(step_index) = completed_steps.iter().copied().filter(|&i| i >= group_start).max() else {
            break;
        };
        let step = &execution.steps[step_index];
        recheck_step_source(
            execution,
            identities,
            &ExecutionStep {
                file_index: step.file_index,
                from_path: step.to_path.clone(),
                to_path: step.from_path.clone(),
                uses_temporary_name: step.uses_temporary_name,
            },
        )?;
        append_event(
            journal,
            &JournalEvent::Started {
                step_index,
                direction: MoveDirection::Reverse,
            },
        )?;
        if let Err(message) = move_no_replace(&step.to_path, &step.from_path) {
            append_event(
                journal,
                &JournalEvent::Failed {
                    step_index,
                    direction: MoveDirection::Reverse,
                    message: message.clone(),
                },
            )?;
            return Err(message);
        }
        append_event(
            journal,
            &JournalEvent::Completed {
                step_index,
                direction: MoveDirection::Reverse,
            },
        )?;
        completed_steps.remove(&step_index);
    }
    Ok(())
}

fn file_completed_at_target(
    execution: &ExecutionPlan,
    file_index: usize,
    completed: &HashSet<usize>,
) -> bool {
    let mut current = execution.files[file_index].original_path.clone();
    let mut touched = false;
    for (step_index, step) in execution.steps.iter().enumerate() {
        if completed.contains(&step_index) && step.file_index == file_index {
            current = step.to_path.clone();
            touched = true;
        }
    }
    touched && current == execution.files[file_index].target_path
}

fn apply_plan_inner(
    execution: &ExecutionPlan,
    journal_path: &Path,
    cancel: &CancelToken,
    mut after_step: impl FnMut(usize) -> bool,
) -> Result<ApplyOutcome, String> {
    validate_execution_plan(execution, journal_path)?;
    let identities: Vec<_> = execution
        .files
        .iter()
        .map(|file| file_identity(&file.original_path))
        .collect::<Result<_, _>>()?;
    recheck_all_sources(execution, &identities)?;
    for step in execution
        .steps
        .iter()
        .filter(|step| step.uses_temporary_name)
    {
        if path_exists(Path::new(&step.to_path))? {
            return Err(format!(
                "The temporary name is already occupied: {}",
                step.to_path
            ));
        }
    }

    let mut journal = OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(journal_path)
        .map_err(|error| format!("Could not create rename journal: {error}"))?;
    write_header(
        &mut journal,
        &JournalHeader {
            version: JOURNAL_VERSION,
            execution: execution.clone(),
            identities: identities.clone(),
        },
    )?;
    append_event(
        &mut journal,
        &JournalEvent::Phase {
            phase: JournalPhase::Applying,
        },
    )?;

    let groups = step_groups(execution);
    let mut completed_steps: HashSet<usize> = HashSet::new();
    let mut failures: Vec<ApplyFailure> = Vec::new();
    let mut failed_file_indices: HashSet<usize> = HashSet::new();
    let mut skipped_file_indices: HashSet<usize> = HashSet::new();
    let mut cancel_requested = cancel.is_cancelled();

    for group in &groups {
        let group_files = group_file_indices(execution, group);
        if cancel_requested {
            for &file_index in &group_files {
                if !file_completed_at_target(execution, file_index, &completed_steps) {
                    skipped_file_indices.insert(file_index);
                }
            }
            continue;
        }

        let group_start = *group.first().unwrap_or(&0);
        let mut group_failed = false;
        let mut group_cancelled_midway = false;

        for &step_index in group {
            let group_started = group.iter().any(|s| completed_steps.contains(s));
            if cancel_requested && !group_started {
                // Haven't started this group; skip it.
                for &file_index in &group_files {
                    if !file_completed_at_target(execution, file_index, &completed_steps) {
                        skipped_file_indices.insert(file_index);
                    }
                }
                group_failed = true;
                break;
            }

            // If cancel was requested but we are mid-group, we must finish the group.
            let step = &execution.steps[step_index];
            if let Err(message) = recheck_step_source(execution, &identities, step) {
                let failure = ApplyFailure {
                    file_index: step.file_index,
                    source_path: execution.files[step.file_index].original_path.clone(),
                    target_path: execution.files[step.file_index].target_path.clone(),
                    message: message.clone(),
                };
                append_event(&mut journal, &JournalEvent::FileFailed {
                    file_index: failure.file_index,
                    source_path: failure.source_path.clone(),
                    target_path: failure.target_path.clone(),
                    message: failure.message.clone(),
                })?;
                failures.push(failure);
                failed_file_indices.insert(step.file_index);
                // Roll back only this group.
                if let Err(rollback_error) = rollback_group_to_boundary(
                    &mut journal,
                    execution,
                    &identities,
                    &mut completed_steps,
                    group_start,
                ) {
                    let _ = append_event(&mut journal, &JournalEvent::Phase { phase: JournalPhase::Recovering });
                    return Err(format!(
                        "{message} Recovery is incomplete and the journal was retained: {rollback_error}"
                    ));
                }
                for &file_index in &group_files {
                    failed_file_indices.insert(file_index);
                }
                group_failed = true;
                break;
            }
            append_event(
                &mut journal,
                &JournalEvent::Started {
                    step_index,
                    direction: MoveDirection::Forward,
                },
            )?;
            if let Err(message) = move_no_replace(&step.from_path, &step.to_path) {
                append_event(
                    &mut journal,
                    &JournalEvent::Failed {
                        step_index,
                        direction: MoveDirection::Forward,
                        message: message.clone(),
                    },
                )?;
                let failure = ApplyFailure {
                    file_index: step.file_index,
                    source_path: execution.files[step.file_index].original_path.clone(),
                    target_path: execution.files[step.file_index].target_path.clone(),
                    message: message.clone(),
                };
                append_event(&mut journal, &JournalEvent::FileFailed {
                    file_index: failure.file_index,
                    source_path: failure.source_path.clone(),
                    target_path: failure.target_path.clone(),
                    message: failure.message.clone(),
                })?;
                failures.push(failure);
                failed_file_indices.insert(step.file_index);
                if let Err(rollback_error) = rollback_group_to_boundary(
                    &mut journal,
                    execution,
                    &identities,
                    &mut completed_steps,
                    group_start,
                ) {
                    let _ = append_event(&mut journal, &JournalEvent::Phase { phase: JournalPhase::Recovering });
                    return Err(format!(
                        "{message} Recovery is incomplete and the journal was retained: {rollback_error}"
                    ));
                }
                for &file_index in &group_files {
                    failed_file_indices.insert(file_index);
                }
                group_failed = true;
                break;
            }
            append_event(
                &mut journal,
                &JournalEvent::Completed {
                    step_index,
                    direction: MoveDirection::Forward,
                },
            )?;
            completed_steps.insert(step_index);

            if after_step(step_index) {
                // Simulated interruption: leave journal as-is for recovery.
                return Err("Simulated interruption; the journal is ready for recovery.".to_string());
            }

            if cancel.is_cancelled() {
                cancel_requested = true;
                // If group is now at a safe boundary, we can stop after this group.
                // If not, keep going to finish this group.
                if files_in_transit_after_set(execution, &completed_steps).is_empty() {
                    group_cancelled_midway = false;
                } else {
                    group_cancelled_midway = true;
                }
            }
        }

        if group_failed {
            // failure already handled
            continue;
        }

        // If cancel requested mid-group, we already finished the loop (meaning we finished group).
        let _ = group_cancelled_midway;
    }

    // Count renamed files (those at final target).
    let mut renamed = 0usize;
    for file_index in 0..execution.files.len() {
        if file_completed_at_target(execution, file_index, &completed_steps) {
            renamed += 1;
        }
    }
    // Skipped are files not renamed and not failed.
    let mut skipped = 0usize;
    for file_index in 0..execution.files.len() {
        if !file_completed_at_target(execution, file_index, &completed_steps)
            && !failed_file_indices.contains(&file_index)
        {
            skipped += 1;
        }
    }
    // Any file in a rolled-back failed group that is not renamed is failed.
    let failed = failed_file_indices
        .iter()
        .filter(|&&index| !file_completed_at_target(execution, index, &completed_steps))
        .count();

    let phase = if cancel_requested {
        JournalPhase::Canceled
    } else if !failures.is_empty() {
        JournalPhase::CompletedWithFailures
    } else {
        JournalPhase::Committed
    };

    append_event(
        &mut journal,
        &JournalEvent::Summary {
            phase,
            renamed,
            failed,
            skipped,
        },
    )?;
    append_event(&mut journal, &JournalEvent::Phase { phase })?;

    Ok(ApplyOutcome {
        phase,
        renamed,
        failed,
        skipped,
        failures,
    })
}
/// Rolls back an interrupted apply, or resumes an interrupted undo.
pub fn recover(journal_path: &Path) -> Result<JournalPhase, String> {
    let (mut file, mut state) = open_journal_for_update(journal_path)?;
    reconcile_active_move(&mut file, &mut state)?;
    if matches!(
        state.phase,
        JournalPhase::Applying | JournalPhase::Recovering | JournalPhase::Undoing
    ) {
        if state.phase != JournalPhase::Undoing {
            append_event(
                &mut file,
                &JournalEvent::Phase {
                    phase: JournalPhase::Recovering,
                },
            )?;
            state.phase = JournalPhase::Recovering;
        }
        rollback(&mut file, state)?;
        let state = read_journal_from_handle(&mut file)?;
        Ok(state.phase)
    } else {
        Ok(state.phase)
    }
}

/// Reverses a committed/canceled/partial-failure batch without replacing any destination.
pub fn undo(journal_path: &Path) -> Result<(), String> {
    let (mut file, mut state) = open_journal_for_update(journal_path)?;
    if !matches!(
        state.phase,
        JournalPhase::Committed | JournalPhase::Canceled | JournalPhase::CompletedWithFailures
    ) {
        return Err("Only a completed rename batch can be undone.".to_string());
    }
    preflight_undo(&state)?;
    append_event(
        &mut file,
        &JournalEvent::Phase {
            phase: JournalPhase::Undoing,
        },
    )?;
    state.phase = JournalPhase::Undoing;
    rollback(&mut file, state)
}

/// Deletes only a valid completed transaction journal, never a source file.
pub fn delete_journal(journal_path: &Path) -> Result<(), String> {
    let state = read_journal(journal_path)?;
    if !matches!(
        state.phase,
        JournalPhase::Committed
            | JournalPhase::Undone
            | JournalPhase::RolledBack
            | JournalPhase::Canceled
            | JournalPhase::CompletedWithFailures
    ) {
        return Err("An active or recoverable journal cannot be deleted.".to_string());
    }
    let journal_key = normalize_path(&journal_path.to_string_lossy());
    if state
        .execution
        .steps
        .iter()
        .flat_map(|step| [&step.from_path, &step.to_path])
        .any(|path| normalize_path(path) == journal_key)
        || state
            .execution
            .files
            .iter()
            .any(|file| normalize_path(&file.original_path) == journal_key)
    {
        return Err("The journal path overlaps a path in the rename plan.".to_string());
    }
    for step in state
        .execution
        .steps
        .iter()
        .filter(|step| step.uses_temporary_name)
    {
        if path_exists(Path::new(&step.to_path))? {
            return Err(format!(
                "The journal cannot be deleted while a temporary file remains: {}",
                step.to_path
            ));
        }
    }
    fs::remove_file(journal_path)
        .map_err(|error| format!("Could not delete the completed rename journal: {error}"))
}

pub fn journal_phase(journal_path: &Path) -> Result<JournalPhase, String> {
    Ok(read_journal(journal_path)?.phase)
}

/// Reads the persisted transaction history, including temporary-name steps.
pub fn journal_history(journal_path: &Path) -> Result<RenameHistory, String> {
    let state = read_journal(journal_path)?;
    let completed_steps = state.completed_steps.len();
    Ok(RenameHistory {
        phase: state.phase,
        execution: state.execution,
        completed_steps,
        renamed: state.renamed_count,
        failed: state.failed_count,
        skipped: state.skipped_count,
        failures: state.failures,
    })
}

/// Returns true when a journal represents an interrupted/recoverable batch
/// (Applying/Recovering/Undoing) that R3 startup recovery should offer to resume/rollback.
pub fn is_interrupted_journal(journal_path: &Path) -> Result<bool, String> {
    let phase = journal_phase(journal_path)?;
    Ok(matches!(
        phase,
        JournalPhase::Applying | JournalPhase::Recovering | JournalPhase::Undoing
    ))
}

/// Lists *.jsonl rename-journal files in a directory (non-recursive).
/// Intended for R3 startup recovery to discover interrupted batches.
pub fn list_journal_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).map_err(|error| format!("Could not read journal directory: {error}"))? {
        let entry = entry.map_err(|error| format!("Could not read journal directory entry: {error}"))?;
        let path = entry.path();
        let is_file = entry
            .file_type()
            .map_err(|error| format!("Could not read journal entry type: {error}"))?
            .is_file();
        if is_file && path.extension().and_then(|ext| ext.to_str()) == Some("jsonl") {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

/// Scans a directory for leftover NameTwin temp files from an old crash.
/// These are reported only and are NEVER deleted by this function.
pub fn scan_leftover_temp_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).map_err(|error| format!("Could not scan directory for leftover temp files: {error}"))? {
        let entry = entry.map_err(|error| format!("Could not read directory entry: {error}"))?;
        let path = entry.path();
        let is_file = entry
            .file_type()
            .map_err(|error| format!("Could not read entry type: {error}"))?
            .is_file();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if is_file && name.starts_with(".nametwin-tmp-") && name.ends_with(".tmp") {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

fn validate_execution_plan(execution: &ExecutionPlan, journal_path: &Path) -> Result<(), String> {
    let journal_key = normalize_path(&journal_path.to_string_lossy());
    if execution
        .steps
        .iter()
        .flat_map(|step| [&step.from_path, &step.to_path])
        .any(|path| normalize_path(path) == journal_key)
        || execution
            .files
            .iter()
            .any(|file| normalize_path(&file.original_path) == journal_key)
    {
        return Err("The journal path overlaps a path in the rename plan.".to_string());
    }
    let mut current_paths: Vec<String> = execution
        .files
        .iter()
        .map(|file| file.original_path.clone())
        .collect();
    let mut step_counts = vec![0usize; execution.files.len()];
    let mut temporary_names = HashSet::new();
    let original_names: HashSet<_> = execution
        .files
        .iter()
        .map(|file| normalize_path(&file.original_path))
        .collect();
    let mut target_names = HashSet::new();
    for file in &execution.files {
        if normalize_parent(&file.original_path) != normalize_parent(&file.target_path) {
            return Err("A rename plan cannot move a file to another folder.".to_string());
        }
        if !target_names.insert(normalize_path(&file.target_path)) {
            return Err("Multiple files in a plan share the same destination.".to_string());
        }
    }
    for step in &execution.steps {
        if step.file_index >= execution.files.len() {
            return Err("The execution plan contains an invalid file reference.".to_string());
        }
        let file = &execution.files[step.file_index];
        if step.from_path != current_paths[step.file_index] {
            return Err("The execution plan contains an out-of-order source path.".to_string());
        }
        if normalize_parent(&step.from_path) != normalize_parent(&step.to_path)
            || normalize_parent(&step.to_path) != normalize_parent(&file.original_path)
        {
            return Err("A rename step cannot move a file to another folder.".to_string());
        }
        if step.uses_temporary_name {
            let file_name = Path::new(&step.to_path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            if !file_name.starts_with(".nametwin-tmp-")
                || !temporary_names.insert(normalize_path(&step.to_path))
                || original_names.contains(&normalize_path(&step.to_path))
                || target_names.contains(&normalize_path(&step.to_path))
            {
                return Err("The execution plan contains an invalid temporary name.".to_string());
            }
        } else if step.to_path != file.target_path {
            return Err("A non-temporary step must use the planned destination.".to_string());
        }
        current_paths[step.file_index] = step.to_path.clone();
        step_counts[step.file_index] += 1;
    }
    for (index, file) in execution.files.iter().enumerate() {
        if step_counts[index] == 0 || current_paths[index] != file.target_path {
            return Err("The execution plan does not reach every planned destination.".to_string());
        }
    }
    Ok(())
}

fn normalize_parent(path: &str) -> String {
    Path::new(path)
        .parent()
        .map(|parent| normalize_path(&parent.to_string_lossy()))
        .unwrap_or_default()
}

/// Re-checks that all planned sources still match the preview (size/mtime and identity when available).
/// This performs no renames and writes nothing.
pub fn recheck_plan(execution: &ExecutionPlan) -> Result<(), String> {
    let identities: Vec<_> = execution
        .files
        .iter()
        .map(|file| file_identity(&file.original_path))
        .collect::<Result<_, _>>()?;
    recheck_all_sources(execution, &identities)?;
    for step in execution
        .steps
        .iter()
        .filter(|step| step.uses_temporary_name)
    {
        if path_exists(Path::new(&step.to_path))? {
            return Err(format!(
                "The temporary name is already occupied: {}",
                step.to_path
            ));
        }
    }
    Ok(())
}

fn recheck_all_sources(
    execution: &ExecutionPlan,
    identities: &[Option<FileIdentity>],
) -> Result<(), String> {
    for (index, file) in execution.files.iter().enumerate() {
        recheck_file(&file.original_path, file)?;
        recheck_identity(&file.original_path, identities[index])?;
    }
    Ok(())
}

fn recheck_step_source(
    execution: &ExecutionPlan,
    identities: &[Option<FileIdentity>],
    step: &ExecutionStep,
) -> Result<(), String> {
    let file = &execution.files[step.file_index];
    recheck_file(&step.from_path, file)?;
    recheck_identity(&step.from_path, identities[step.file_index])
}

fn recheck_identity(path: &str, expected: Option<FileIdentity>) -> Result<(), String> {
    match expected {
        Some(expected) => {
            if file_identity(path)? == Some(expected) {
                Ok(())
            } else {
                Err(format!(
                    "The source was replaced since preview: {path} (file identity differs)."
                ))
            }
        }
        None => Ok(()), // identity unavailable (e.g. UNC/SMB or unsupported volume): fall back to size+mtime
    }
}

fn recheck_file(path: &str, expected: &PlannedFileMove) -> Result<(), String> {
    let metadata = fs::metadata(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            format!("The source file was not found: {path}")
        } else {
            format!("Could not re-check source file {path}: {error}")
        }
    })?;
    if !metadata.is_file() {
        return Err(format!("The source is no longer a file: {path}"));
    }
    let modified = modified_unix_ms(&metadata)?;
    if metadata.len() != expected.size_bytes || modified != expected.modified_unix_ms {
        return Err(format!(
            "The source changed since preview: {path} (size or modified time differs)."
        ));
    }
    Ok(())
}

fn modified_unix_ms(metadata: &fs::Metadata) -> Result<u64, String> {
    let modified = metadata
        .modified()
        .map_err(|error| format!("Could not read the file's modified time: {error}"))?;
    modified
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .map_err(|_| "The file's modified time predates the Unix epoch.".to_string())
}

fn is_unc_path(path: &str) -> bool {
    let normalized = path.replace('/', "\\");
    normalized.starts_with("\\\\?\\UNC\\") || (normalized.starts_with("\\\\") && !normalized.starts_with("\\\\?\\"))
}

#[cfg(windows)]
fn file_identity(path: &str) -> Result<Option<FileIdentity>, String> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_NORMAL,
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    // Network/UNC paths may not provide stable file IDs; fall back to size+mtime.
    if is_unc_path(path) {
        return Ok(None);
    }

    let wide = extended_path(Path::new(path))?;
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        let code = unsafe { GetLastError() };
        return Err(win32_move_error_message(code, path, path));
    }

    let mut information = unsafe { std::mem::zeroed::<BY_HANDLE_FILE_INFORMATION>() };
    let succeeded = unsafe { GetFileInformationByHandle(handle, &mut information) };
    let code = if succeeded == 0 {
        Some(unsafe { GetLastError() })
    } else {
        None
    };
    unsafe {
        CloseHandle(handle);
    }
    if let Some(_code) = code {
        // Some volumes do not support file IDs; fall back to size+mtime.
        return Ok(None);
    }
    let file_index = (u64::from(information.nFileIndexHigh) << 32)
        | u64::from(information.nFileIndexLow);
    if file_index == 0 {
        return Ok(None);
    }
    Ok(Some(FileIdentity {
        volume_serial: information.dwVolumeSerialNumber,
        file_index,
    }))
}

#[cfg(not(windows))]
fn file_identity(path: &str) -> Result<Option<FileIdentity>, String> {
    Err(format!(
        "File identity checks are supported only on Windows: {path}"
    ))
}

fn write_header(file: &mut File, header: &JournalHeader) -> Result<(), String> {
    let mut bytes =
        serde_json::to_vec(header).map_err(|error| format!("Could not encode journal: {error}"))?;
    bytes.push(b'\n');
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("Could not write rename journal: {error}"))
}

fn append_event(file: &mut File, event: &JournalEvent) -> Result<(), String> {
    let mut bytes =
        serde_json::to_vec(event).map_err(|error| format!("Could not encode journal: {error}"))?;
    bytes.push(b'\n');
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("Could not write rename journal: {error}"))
}

fn read_journal(journal_path: &Path) -> Result<JournalState, String> {
    let mut file = File::open(journal_path)
        .map_err(|error| format!("Could not open rename journal: {error}"))?;
    read_journal_from_handle(&mut file)
}

fn read_journal_from_handle(file: &mut File) -> Result<JournalState, String> {
    file.seek(SeekFrom::Start(0))
        .map_err(|error| format!("Could not read rename journal: {error}"))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|error| format!("Could not read rename journal: {error}"))?;
    let mut lines = bytes.split_inclusive(|byte| *byte == b'\n');
    let header_line = lines
        .next()
        .ok_or_else(|| "The rename journal is empty.".to_string())?;
    let header: JournalHeader = serde_json::from_slice(header_line)
        .map_err(|error| format!("The rename journal header is invalid: {error}"))?;
    if header.version != JOURNAL_VERSION {
        return Err("The rename journal uses an unsupported version.".to_string());
    }

    let mut state = JournalState {
        execution: header.execution,
        identities: header.identities,
        phase: JournalPhase::Applying,
        completed_steps: HashSet::new(),
        active_move: None,
        failures: Vec::new(),
        renamed_count: 0,
        failed_count: 0,
        skipped_count: 0,
    };
    if state.identities.len() != state.execution.files.len() {
        return Err("The rename journal has an invalid file-identity table.".to_string());
    }
    for (line_index, line) in lines.enumerate() {
        if line.is_empty() || line == b"\n" {
            continue;
        }
        let event: JournalEvent = match serde_json::from_slice(line) {
            Ok(event) => event,
            Err(_) if !line.ends_with(b"\n") => break,
            Err(error) => {
                return Err(format!(
                    "Rename journal event {} is invalid: {error}",
                    line_index + 2
                ))
            }
        };
        match event {
            JournalEvent::Phase { phase } => state.phase = phase,
            JournalEvent::Started {
                step_index,
                direction,
            } => {
                if state.active_move.is_some() {
                    return Err("The rename journal has overlapping move records.".to_string());
                }
                state.active_move = Some(ActiveMove {
                    step_index,
                    direction,
                });
            }
            JournalEvent::Completed {
                step_index,
                direction,
            } => apply_journal_step(&mut state, step_index, direction)?,
            JournalEvent::Failed {
                step_index,
                direction,
                message: _,
            } => match &state.active_move {
                Some(active)
                    if active.step_index == step_index && active.direction == direction =>
                {
                    state.active_move = None;
                }
                _ => return Err("The rename journal has an unmatched failed move.".to_string()),
            },
            JournalEvent::FileFailed {
                file_index,
                source_path,
                target_path,
                message,
            } => {
                state.failures.push(ApplyFailure {
                    file_index,
                    source_path,
                    target_path,
                    message,
                });
            }
            JournalEvent::Summary {
                phase,
                renamed,
                failed,
                skipped,
            } => {
                state.phase = phase;
                state.renamed_count = renamed;
                state.failed_count = failed;
                state.skipped_count = skipped;
            }
        }
    }
    Ok(state)
}

fn apply_journal_step(
    state: &mut JournalState,
    step_index: usize,
    direction: MoveDirection,
) -> Result<(), String> {
    match &state.active_move {
        Some(active) if active.step_index == step_index && active.direction == direction => {}
        _ => return Err("The rename journal has an unmatched completed move.".to_string()),
    }
    match direction {
        MoveDirection::Forward => {
            if !state.completed_steps.insert(step_index) {
                return Err("The rename journal has a duplicate completed step.".to_string());
            }
        }
        MoveDirection::Reverse => {
            if !state.completed_steps.remove(&step_index) {
                return Err("The rename journal has an unmatched undo step.".to_string());
            }
        }
    }
    state.active_move = None;
    Ok(())
}

fn open_journal_for_update(journal_path: &Path) -> Result<(File, JournalState), String> {
    let mut writer = OpenOptions::new()
        .read(true)
        .write(true)
        .open(journal_path)
        .map_err(|error| format!("Could not update rename journal: {error}"))?;
    let state = read_journal_from_handle(&mut writer)?;
    let bytes = fs::read(journal_path)
        .map_err(|error| format!("Could not inspect rename journal: {error}"))?;
    if !bytes.ends_with(b"\n") {
        let valid_length = bytes
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map(|index| (index + 1) as u64)
            .ok_or_else(|| "The rename journal has no complete header.".to_string())?;
        writer
            .set_len(valid_length)
            .map_err(|error| format!("Could not repair the rename journal: {error}"))?;
    }
    writer
        .seek(SeekFrom::End(0))
        .map_err(|error| format!("Could not seek to the end of rename journal: {error}"))?;
    Ok((writer, state))
}

fn reconcile_active_move(file: &mut File, state: &mut JournalState) -> Result<(), String> {
    let Some(active) = state.active_move.clone() else {
        return Ok(());
    };
    let step = state
        .execution
        .steps
        .get(active.step_index)
        .ok_or_else(|| "The journal refers to a missing execution step.".to_string())?;
    let (from, to) = match active.direction {
        MoveDirection::Forward => (&step.from_path, &step.to_path),
        MoveDirection::Reverse => (&step.to_path, &step.from_path),
    };
    let from_exists = path_exists(Path::new(from))?;
    let to_exists = path_exists(Path::new(to))?;
    let expected_identity = state.identities[state.execution.steps[active.step_index].file_index];
    let expected_file = &state.execution.files[step.file_index];

    let (from_is_transaction_file, to_is_transaction_file) = match expected_identity {
        Some(expected) => {
            let from_identity = if from_exists { file_identity(from)? } else { None };
            let to_identity = if to_exists { file_identity(to)? } else { None };
            (
                from_identity == Some(expected),
                to_identity == Some(expected),
            )
        }
        None => {
            // Identity unavailable (e.g. UNC/SMB): fall back to size+mtime.
            let from_matches = from_exists && recheck_file(from, expected_file).is_ok();
            let to_matches = to_exists && recheck_file(to, expected_file).is_ok();
            (from_matches, to_matches)
        }
    };

    if !from_is_transaction_file && to_is_transaction_file {
        append_event(
            file,
            &JournalEvent::Completed {
                step_index: active.step_index,
                direction: active.direction,
            },
        )?;
        apply_journal_step(state, active.step_index, active.direction)?;
    } else if from_is_transaction_file && !to_is_transaction_file {
        append_event(
            file,
            &JournalEvent::Failed {
                step_index: active.step_index,
                direction: active.direction,
                message: "Move did not occur before interruption.".to_string(),
            },
        )?;
        state.active_move = None;
    } else {
        return Err(format!(
            "Cannot safely determine whether an interrupted move completed: {from} -> {to}"
        ));
    }
    Ok(())
}

fn rollback_to_safe_state(file: &mut File, mut state: JournalState, undoing: bool) -> Result<JournalState, String> {
    let target_phase = if undoing {
        JournalPhase::Undoing
    } else {
        JournalPhase::Recovering
    };
    if state.phase != target_phase {
        append_event(
            file,
            &JournalEvent::Phase {
                phase: target_phase,
            },
        )?;
        state.phase = target_phase;
    }

    let groups = step_groups(&state.execution);
    loop {
        let step_index = if undoing {
            match state.completed_steps.iter().copied().max() {
                Some(v) => v,
                None => break,
            }
        } else {
            // Roll back partially completed groups (in-transit / not at safe boundary).
            let dirty_group = groups.iter().find(|group| {
                let completed_count = group.iter().filter(|s| state.completed_steps.contains(s)).count();
                completed_count > 0 && completed_count < group.len()
            });
            match dirty_group {
                Some(group) => match group.iter().copied().filter(|s| state.completed_steps.contains(s)).max() {
                    Some(v) => v,
                    None => break,
                },
                None => break,
            }
        };

        let step = &state.execution.steps[step_index];
        recheck_step_source(
            &state.execution,
            &state.identities,
            &ExecutionStep {
                file_index: step.file_index,
                from_path: step.to_path.clone(),
                to_path: step.from_path.clone(),
                uses_temporary_name: step.uses_temporary_name,
            },
        )?;
        append_event(
            file,
            &JournalEvent::Started {
                step_index,
                direction: MoveDirection::Reverse,
            },
        )?;
        if let Err(message) = move_no_replace(&step.to_path, &step.from_path) {
            append_event(
                file,
                &JournalEvent::Failed {
                    step_index,
                    direction: MoveDirection::Reverse,
                    message: message.clone(),
                },
            )?;
            return Err(message);
        }
        append_event(
            file,
            &JournalEvent::Completed {
                step_index,
                direction: MoveDirection::Reverse,
            },
        )?;
        state.completed_steps.remove(&step_index);
    }

    Ok(state)
}

fn rollback(file: &mut File, state: JournalState) -> Result<(), String> {
    let undoing = state.phase == JournalPhase::Undoing;
    let mut state = rollback_to_safe_state(file, state, undoing)?;
    let final_phase = if undoing {
        JournalPhase::Undone
    } else if state.completed_steps.is_empty() {
        JournalPhase::RolledBack
    } else {
        let all_done = state.execution.steps.len() == state.completed_steps.len()
            && files_in_transit_after_set(&state.execution, &state.completed_steps).is_empty()
            && state.execution.files.iter().enumerate().all(|(i, _)| file_completed_at_target(&state.execution, i, &state.completed_steps));
        if all_done {
            let renamed = state.execution.files.len();
            append_event(
                file,
                &JournalEvent::Summary {
                    phase: JournalPhase::Committed,
                    renamed,
                    failed: 0,
                    skipped: 0,
                },
            )?;
            JournalPhase::Committed
        } else {
            let mut renamed = 0usize;
            for file_index in 0..state.execution.files.len() {
                if file_completed_at_target(&state.execution, file_index, &state.completed_steps) {
                    renamed += 1;
                }
            }
            let skipped = state
                .execution
                .files
                .len()
                .saturating_sub(renamed + state.failed_count);
            append_event(
                file,
                &JournalEvent::Summary {
                    phase: JournalPhase::Canceled,
                    renamed,
                    failed: state.failed_count,
                    skipped,
                },
            )?;
            JournalPhase::Canceled
        }
    };
    append_event(file, &JournalEvent::Phase { phase: final_phase })?;
    state.phase = final_phase;
    let _ = state;
    Ok(())
}

fn preflight_undo(state: &JournalState) -> Result<(), String> {
    let mut current_paths: Vec<String> = state
        .execution
        .files
        .iter()
        .map(|file| file.original_path.clone())
        .collect();
    let mut touched = vec![false; state.execution.files.len()];
    for (step_index, step) in state.execution.steps.iter().enumerate() {
        if state.completed_steps.contains(&step_index) {
            current_paths[step.file_index] = step.to_path.clone();
            touched[step.file_index] = true;
        }
    }
    let transaction_paths: HashSet<String> = current_paths
        .iter()
        .enumerate()
        .filter(|(index, _)| touched[*index])
        .map(|(_, path)| normalize_path(path))
        .collect();
    for (index, file) in state.execution.files.iter().enumerate() {
        if !touched[index] {
            continue;
        }
        if path_exists(Path::new(&file.original_path))?
            && !transaction_paths.contains(&normalize_path(&file.original_path))
        {
            return Err(format!(
                "Undo would overwrite a file that now occupies the original name: {}",
                file.original_path
            ));
        }
    }
    for (index, current_path) in current_paths.iter().enumerate() {
        if !touched[index] {
            continue;
        }
        recheck_file(current_path, &state.execution.files[index])?;
        recheck_identity(current_path, state.identities[index])?;
    }
    Ok(())
}

fn normalize_path(path: &str) -> String {
    let mut normalized = path.replace('/', "\\");
    let unc_prefix = "\\\\?\\UNC\\";
    if normalized
        .get(..unc_prefix.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(unc_prefix))
    {
        normalized = format!("\\\\{}", &normalized[unc_prefix.len()..]);
    } else if let Some(rest) = normalized.strip_prefix("\\\\?\\") {
        normalized = rest.to_string();
    }
    normalized.trim_end_matches('\\').to_lowercase()
}

fn path_exists(path: &Path) -> Result<bool, String> {
    path.try_exists()
        .map_err(|error| format!("Could not inspect path {}: {error}", path.display()))
}

#[cfg(windows)]
fn extended_path(path: &Path) -> Result<Vec<u16>, String> {
    use std::os::windows::ffi::OsStrExt;

    if !path.is_absolute() {
        return Err(format!("Rename paths must be absolute: {}", path.display()));
    }
    let mut raw: Vec<u16> = path.as_os_str().encode_wide().collect();
    for unit in &mut raw {
        if *unit == b'/' as u16 {
            *unit = b'\\' as u16;
        }
    }
    let prefix: Vec<u16> = "\\\\?\\".encode_utf16().collect();
    let unc: Vec<u16> = "\\\\".encode_utf16().collect();
    let already_extended = raw.starts_with(&prefix);
    let mut result = if already_extended {
        raw
    } else if raw.starts_with(&unc) {
        let unc_prefix: Vec<u16> = "\\\\?\\UNC\\".encode_utf16().collect();
        [unc_prefix, raw[2..].to_vec()].concat()
    } else {
        [prefix, raw].concat()
    };
    if result.len() > 32_766 {
        return Err("The full path exceeds Windows' maximum supported length.".to_string());
    }
    result.push(0);
    Ok(result)
}

#[cfg(windows)]
fn move_no_replace(from: &str, to: &str) -> Result<(), String> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

    let from_wide = extended_path(Path::new(from))?;
    let to_wide = extended_path(Path::new(to))?;
    // flags=0 deliberately omits MOVEFILE_REPLACE_EXISTING.
    let moved = unsafe { MoveFileExW(from_wide.as_ptr(), to_wide.as_ptr(), 0) };
    if moved != 0 {
        return Ok(());
    }

    let code = unsafe { GetLastError() };
    Err(win32_move_error_message(code, from, to))
}

fn win32_move_error_message(code: u32, from: &str, to: &str) -> String {
    let detail = match code {
        2 | 3 => "file or path not found",
        5 => "access denied",
        32 | 33 => "file is in use",
        80 | 183 => "a file with that name already exists",
        _ => "Windows refused the rename",
    };
    format!("{detail} (Win32 error {code}): {from} -> {to}")
}

#[cfg(not(windows))]
fn move_no_replace(from: &str, to: &str) -> Result<(), String> {
    Err(format!(
        "Safe no-replace renames are supported only on Windows: {from} -> {to}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rename::{
        plan_renames, CaseMode, RenameOperation, RenameRule, RenameRules, RenameSource,
    };
    use std::ffi::OsStr;
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "nametwin-rename-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("create isolated test directory");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).expect("remove isolated test directory");
        }
    }

    fn source(path: &Path) -> RenameSource {
        let metadata = fs::metadata(path).expect("read source metadata");
        RenameSource {
            path: path.to_string_lossy().into_owned(),
            folder: path.parent().unwrap().to_string_lossy().into_owned(),
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            size_bytes: metadata.len(),
            modified_unix_ms: modified_unix_ms(&metadata).unwrap(),
        }
    }

    fn existing(path: &Path) -> ExistingFile {
        ExistingFile {
            path: path.to_string_lossy().into_owned(),
            folder: path.parent().unwrap().to_string_lossy().into_owned(),
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
        }
    }

    fn add_text_rules(text: &str, position: crate::rename::TextPosition) -> RenameRules {
        RenameRules {
            rules: vec![RenameRule {
                enabled: true,
                operation: RenameOperation::AddText {
                    text: text.to_string(),
                    position,
                    separator: String::new(),
                },
            }],
            ..RenameRules::default()
        }
    }

    fn make_plan(
        paths: &[PathBuf],
        existing_paths: &[PathBuf],
        rules: &RenameRules,
    ) -> ExecutionPlan {
        let sources: Vec<_> = paths.iter().map(|path| source(path)).collect();
        let existing: Vec<_> = existing_paths.iter().map(|path| existing(path)).collect();
        let preview = plan_renames(&sources, &existing, rules);
        assert_eq!(preview.counts.conflicts, 0);
        assert_eq!(preview.counts.problems, 0);
        build_execution_plan(&preview, &existing).unwrap()
    }

    fn content(path: &Path) -> String {
        fs::read_to_string(path).expect("read test file")
    }

    fn journal(dir: &TempDir) -> PathBuf {
        dir.path().join("transaction.journal")
    }

    fn helper_child(env_key: &str, value: &Path) -> Child {
        Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("rename_apply::tests::external_actor_helper")
            .arg("--nocapture")
            .env(env_key, value)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn isolated helper process")
    }

    #[test]
    fn leftover_temp_files_are_reported_but_never_deleted() {
        let dir = TempDir::new();
        let real = dir.path().join("real.txt");
        fs::write(&real, "keep").unwrap();
        let orphan = dir.path().join(".nametwin-tmp-999-1.tmp");
        fs::write(&orphan, "staged").unwrap();
        let other = dir.path().join("notes.tmp");
        fs::write(&other, "ignore").unwrap();

        let found = scan_leftover_temp_files(dir.path()).unwrap();
        assert_eq!(found, vec![orphan.clone()]);
        // Reported only - never deleted.
        assert!(orphan.exists());
        assert_eq!(content(&orphan), "staged");
        assert_eq!(content(&real), "keep");
    }

    #[test]
    fn identity_unavailable_falls_back_to_size_and_mtime() {
        let dir = TempDir::new();
        let path = dir.path().join("file.txt");
        fs::write(&path, "content").unwrap();
        let metadata = fs::metadata(&path).unwrap();
        let expected = PlannedFileMove {
            original_path: path.to_string_lossy().into_owned(),
            target_path: path.to_string_lossy().into_owned(),
            size_bytes: metadata.len(),
            modified_unix_ms: modified_unix_ms(&metadata).unwrap(),
        };
        // Identity unavailable (UNC/SMB or volume without file ID) must not block.
        recheck_file(&path.to_string_lossy(), &expected).unwrap();
        recheck_identity(&path.to_string_lossy(), None).unwrap();

        // If size/mtime changed, fallback still catches it.
        let mut changed = expected.clone();
        changed.size_bytes += 1;
        assert!(recheck_file(&path.to_string_lossy(), &changed).is_err());

        assert!(is_unc_path(r"\\server\share\file.txt"));
        assert!(is_unc_path(r"\\?\UNC\server\share\file.txt"));
        assert!(!is_unc_path(r"C:\folder\file.txt"));
        assert!(!is_unc_path(r"\\?\C:\folder\file.txt"));
    }

    #[test]
    fn windows_move_errors_have_actionable_messages() {
        assert!(win32_move_error_message(32, "from", "to").contains("file is in use"));
        assert!(win32_move_error_message(5, "from", "to").contains("access denied"));
        assert!(win32_move_error_message(183, "from", "to").contains("already exists"));
        assert!(win32_move_error_message(2, "from", "to").contains("not found"));
    }

    #[test]
    fn external_actor_helper() {
        if let Ok(path) = std::env::var("NAMETWIN_CREATE_FILE") {
            fs::write(path, "external").expect("create file as another process");
        }
        #[cfg(windows)]
        if let Ok(path) = std::env::var("NAMETWIN_LOCK_FILE") {
            lock_file_for_parent(&path);
        }
    }

    #[cfg(windows)]
    fn lock_file_for_parent(path: &str) {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        };

        let wide: Vec<u16> = OsStr::new(path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            panic!("helper could not open lock file");
        }
        let ready = format!("{path}.ready");
        fs::write(&ready, "ready").expect("signal locked file ready");
        let release = format!("{path}.release");
        while !Path::new(&release).exists() {
            thread::sleep(Duration::from_millis(10));
        }
        unsafe {
            CloseHandle(handle);
        }
    }

    #[cfg(windows)]
    #[test]
    fn direct_case_only_move_is_verified_on_this_windows_volume() {
        for _ in 0..5 {
            let dir = TempDir::new();
            let old = dir.path().join("mamal.xlsx");
            let new = dir.path().join("Mamal.xlsx");
            fs::write(&old, "case-only").unwrap();
            move_no_replace(&old.to_string_lossy(), &new.to_string_lossy()).unwrap();
            assert_eq!(content(&new), "case-only");
            let names: Vec<_> = fs::read_dir(dir.path())
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            assert_eq!(names, vec!["Mamal.xlsx"]);
        }
    }

    #[cfg(windows)]
    #[test]
    fn execution_plan_stages_case_only_moves_and_cycles() {
        let dir = TempDir::new();
        let a = dir.path().join("mamal.xlsx");
        fs::write(&a, "a").unwrap();
        let case_plan = make_plan(
            &[a.clone()],
            &[a.clone()],
            &RenameRules {
                rules: vec![RenameRule {
                    enabled: true,
                    operation: RenameOperation::ChangeCase {
                        mode: CaseMode::TitleCase,
                    },
                }],
                ..RenameRules::default()
            },
        );
        assert_eq!(case_plan.steps.len(), 2);
        assert!(case_plan.steps[0].uses_temporary_name);
        assert_eq!(
            Path::new(&case_plan.steps[0].from_path).parent(),
            Path::new(&case_plan.steps[0].to_path).parent()
        );
        assert!(!Path::new(&case_plan.steps[0].to_path).exists());
        let case_journal = dir.path().join("case-only.journal");
        apply_plan(&case_plan, &case_journal, &CancelToken::new()).unwrap();
        let case_names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|entry| {
                let name = entry.unwrap().file_name().to_string_lossy().into_owned();
                name.ends_with(".xlsx").then_some(name)
            })
            .collect();
        assert_eq!(case_names, vec!["Mamal.xlsx"]);
        undo(&case_journal).unwrap();
        assert_eq!(content(&a), "a");

        let b = dir.path().join("b.xlsx");
        fs::write(&b, "b").unwrap();
        let swap_rules = RenameRules {
            rules: vec![
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "mamal".into(),
                        replacement: "__swap__".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "b".into(),
                        replacement: "mamal".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "__swap__".into(),
                        replacement: "b".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
            ],
            ..RenameRules::default()
        };
        let swap_plan = make_plan(
            &[a.clone(), b.clone()],
            &[a.clone(), b.clone()],
            &swap_rules,
        );
        assert!(swap_plan.steps.iter().any(|step| step.uses_temporary_name));
        let mut temp_names = HashSet::new();
        for step in &swap_plan.steps {
            if step.uses_temporary_name {
                assert!(temp_names.insert(normalize_path(&step.to_path)));
                assert!(!Path::new(&step.to_path).exists());
            }
        }
        let swap_journal = dir.path().join("swap.journal");
        apply_plan(&swap_plan, &swap_journal, &CancelToken::new()).unwrap();
        let saved = journal_history(&swap_journal).unwrap();
        assert_eq!(saved.execution, swap_plan);
        assert_eq!(saved.phase, JournalPhase::Committed);
        assert!(saved
            .execution
            .steps
            .iter()
            .any(|step| step.uses_temporary_name));
        assert_eq!(content(&a), "b");
        assert_eq!(content(&b), "a");
        undo(&swap_journal).unwrap();
        assert_eq!(content(&a), "a");
        assert_eq!(content(&b), "b");
    }

    #[test]
    fn temporary_names_avoid_every_existing_name_in_the_directory() {
        let dir = TempDir::new();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.txt");
        fs::write(&a, "A").unwrap();
        fs::write(&b, "B").unwrap();
        let start = TEMP_COUNTER.load(Ordering::Relaxed);
        let mut existing_paths = vec![a.clone(), b.clone()];
        for offset in 0..128 {
            let path = dir.path().join(format!(
                ".nametwin-tmp-{}-{}.tmp",
                std::process::id(),
                start + offset
            ));
            fs::write(&path, "occupied").unwrap();
            existing_paths.push(path);
        }
        let rules = RenameRules {
            rules: vec![
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "a".into(),
                        replacement: "__swap__".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "b".into(),
                        replacement: "a".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "__swap__".into(),
                        replacement: "b".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
            ],
            ..RenameRules::default()
        };
        let plan = make_plan(&[a, b], &existing_paths, &rules);
        let blocked_names: HashSet<_> = existing_paths
            .iter()
            .map(|path| normalize_path(&path.to_string_lossy()))
            .collect();
        for step in &plan.steps {
            if step.uses_temporary_name {
                assert!(!blocked_names.contains(&normalize_path(&step.to_path)));
                assert!(!Path::new(&step.to_path).exists());
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn target_created_after_preview_is_not_overwritten() {
        let dir = TempDir::new();
        let source_path = dir.path().join("source.txt");
        let target_path = dir.path().join("target.txt");
        fs::write(&source_path, "original source").unwrap();
        let plan = make_plan(
            &[source_path.clone()],
            &[source_path.clone()],
            &RenameRules {
                rules: vec![RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "source".into(),
                        replacement: "target".into(),
                        match_case: true,
                        whole_word: false,
                    },
                }],
                ..RenameRules::default()
            },
        );
        assert_eq!(
            plan.files[0].target_path,
            target_path.to_string_lossy().to_string()
        );

        let mut child = helper_child("NAMETWIN_CREATE_FILE", &target_path);
        assert!(child.wait().unwrap().success());
        let journal_path = journal(&dir);
        let outcome = apply_plan(&plan, &journal_path, &CancelToken::new()).unwrap();
        assert_eq!(outcome.phase, JournalPhase::CompletedWithFailures);
        assert_eq!(outcome.renamed, 0);
        assert_eq!(outcome.failed, 1);
        assert_eq!(outcome.failures.len(), 1);
        assert!(outcome.failures[0].message.contains("already exists"), "{}", outcome.failures[0].message);
        assert_eq!(content(&source_path), "original source");
        assert_eq!(content(&target_path), "external");
        let history = journal_history(&journal_path).unwrap();
        assert_eq!(history.phase, JournalPhase::CompletedWithFailures);
        assert_eq!(history.failures.len(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn locked_source_is_reported_as_in_use_by_another_process() {
        let dir = TempDir::new();
        let source_path = dir.path().join("source.txt");
        fs::write(&source_path, "locked content").unwrap();
        let plan = make_plan(
            &[source_path.clone()],
            &[source_path.clone()],
            &add_text_rules("new-", crate::rename::TextPosition::Start),
        );
        let mut child = helper_child("NAMETWIN_LOCK_FILE", &source_path);
        let ready = PathBuf::from(format!("{}.ready", source_path.display()));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ready.exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(ready.exists(), "lock helper did not become ready");
        let journal_path = journal(&dir);
        let outcome = apply_plan(&plan, &journal_path, &CancelToken::new()).unwrap();
        fs::write(format!("{}.release", source_path.display()), "release").unwrap();
        assert!(child.wait().unwrap().success());
        assert_eq!(outcome.phase, JournalPhase::CompletedWithFailures);
        assert_eq!(outcome.renamed, 0);
        assert_eq!(outcome.failed, 1);
        assert!(outcome.failures[0].message.contains("file is in use"), "{}", outcome.failures[0].message);
        assert_eq!(content(&source_path), "locked content");
        let history = journal_history(&journal_path).unwrap();
        assert_eq!(history.failed, 1);
        assert!(history.failures[0].message.contains("file is in use"));
    }

    #[cfg(windows)]
    #[test]
    fn interrupted_swap_recovers_after_first_temp_and_last_step() {
        let dir = TempDir::new();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.txt");
        fs::write(&a, "A").unwrap();
        fs::write(&b, "B").unwrap();
        let rules = RenameRules {
            rules: vec![
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "a".into(),
                        replacement: "__swap__".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "b".into(),
                        replacement: "a".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "__swap__".into(),
                        replacement: "b".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
            ],
            ..RenameRules::default()
        };
        let plan = make_plan(&[a.clone(), b.clone()], &[a.clone(), b.clone()], &rules);
        assert_eq!(plan.steps.len(), 3);
        assert!(plan.steps[0].uses_temporary_name, "swap must stage through a temporary name first");

        // Crash after the first step (the temp/staging step), after the middle step,
        // and after the last step. Every case must leave no lost/overwritten files.
        for crash_after in [0usize, 1, plan.steps.len() - 1] {
            let case_dir = TempDir::new();
            let a = case_dir.path().join("a.txt");
            let b = case_dir.path().join("b.txt");
            fs::write(&a, "A").unwrap();
            fs::write(&b, "B").unwrap();
            let local_plan = make_plan(&[a.clone(), b.clone()], &[a.clone(), b.clone()], &rules);
            let journal_path = journal(&case_dir);
            let error = apply_plan_inner(&local_plan, &journal_path, &CancelToken::new(), |step| {
                step == crash_after
            })
            .unwrap_err();
            assert!(error.contains("Simulated interruption"));
            let phase = recover(&journal_path).unwrap();
            if crash_after == local_plan.steps.len() - 1 {
                // All steps completed on disk before the crash; completing is safe.
                assert_eq!(phase, JournalPhase::Committed);
                assert_eq!(content(&a), "B");
                assert_eq!(content(&b), "A");
                undo(&journal_path).unwrap();
            } else {
                // Mid-swap (in-transit temp/group): roll back only that group.
                assert_eq!(phase, JournalPhase::RolledBack);
            }
            assert_eq!(content(&a), "A");
            assert_eq!(content(&b), "B");
            // No temp files left behind.
            let leftovers: Vec<_> = fs::read_dir(case_dir.path())
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|n| n.contains(".nametwin-tmp-"))
                .collect();
            assert!(leftovers.is_empty(), "temp leftovers: {leftovers:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn interrupted_chain_recovers_after_its_first_step() {
        let dir = TempDir::new();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.txt");
        fs::write(&a, "A").unwrap();
        fs::write(&b, "B").unwrap();
        let rules = RenameRules {
            rules: vec![
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "a".into(),
                        replacement: "__chain__".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "b".into(),
                        replacement: "c".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "__chain__".into(),
                        replacement: "b".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
            ],
            ..RenameRules::default()
        };
        let plan = make_plan(&[a.clone(), b.clone()], &[a.clone(), b.clone()], &rules);
        assert_eq!(plan.files[0].target_path, b.to_string_lossy().to_string());
        assert_eq!(
            plan.files[1].target_path,
            dir.path().join("c.txt").to_string_lossy().to_string()
        );
        let journal_path = journal(&dir);
        let error = apply_plan_inner(&plan, &journal_path, &CancelToken::new(), |step| step == 0)
            .unwrap_err();
        assert!(error.contains("Simulated interruption"));
        // Step 0 (b->c) completed as a safe independent group; step 1 never started.
        // Recovery rolls back only the incomplete group (none) and preserves completed work.
        assert_eq!(recover(&journal_path).unwrap(), JournalPhase::Canceled);
        let c = dir.path().join("c.txt");
        assert_eq!(content(&a), "A"); // not renamed
        assert_eq!(content(&c), "B"); // renamed and preserved
        let history = journal_history(&journal_path).unwrap();
        assert_eq!(history.renamed, 1);
        assert_eq!(history.skipped, 1);
        undo(&journal_path).unwrap();
        assert_eq!(content(&a), "A");
        assert_eq!(content(&b), "B");
    }

    #[cfg(windows)]
    #[test]
    fn recovery_reconciles_a_move_after_a_partial_journal_event() {
        let dir = TempDir::new();
        let source_path = dir.path().join("source.txt");
        fs::write(&source_path, "source").unwrap();
        let plan = make_plan(
            &[source_path.clone()],
            &[source_path.clone()],
            &add_text_rules("new-", crate::rename::TextPosition::Start),
        );
        let journal_path = journal(&dir);
        let error = apply_plan_inner(&plan, &journal_path, &CancelToken::new(), |step| step == 0)
            .unwrap_err();
        assert!(error.contains("Simulated interruption"));

        let bytes = fs::read(&journal_path).unwrap();
        let lines: Vec<_> = bytes.split_inclusive(|byte| *byte == b'\n').collect();
        assert!(lines
            .last()
            .unwrap()
            .starts_with(b"{\"event\":\"completed\""));
        let mut damaged = lines[..lines.len() - 1].concat();
        damaged.extend_from_slice(b"{\"event\":\"completed\"");
        fs::write(&journal_path, damaged).unwrap();

        // The move completed on disk; recovery reconciles the partial journal and completes safely.
        assert_eq!(recover(&journal_path).unwrap(), JournalPhase::Committed);
        assert!(!source_path.exists());
        assert_eq!(content(Path::new(&plan.files[0].target_path)), "source");
        // Undo still works after reconciliation.
        undo(&journal_path).unwrap();
        assert_eq!(content(&source_path), "source");
        assert!(!Path::new(&plan.files[0].target_path).exists());
    }

    #[cfg(windows)]
    #[test]
    fn target_created_between_swap_steps_is_preserved_with_staged_source() {
        let dir = TempDir::new();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.txt");
        fs::write(&a, "A").unwrap();
        fs::write(&b, "B").unwrap();
        let rules = RenameRules {
            rules: vec![
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "a".into(),
                        replacement: "__swap__".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "b".into(),
                        replacement: "a".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "__swap__".into(),
                        replacement: "b".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
            ],
            ..RenameRules::default()
        };
        let plan = make_plan(&[a.clone(), b.clone()], &[a.clone(), b.clone()], &rules);
        assert!(plan.steps[0].uses_temporary_name);
        let staged_a = PathBuf::from(&plan.steps[0].to_path);
        let journal_path = journal(&dir);
        let mut actor = None;
        let error = apply_plan_inner(&plan, &journal_path, &CancelToken::new(), |step| {
            if step == 0 {
                actor = Some(helper_child("NAMETWIN_CREATE_FILE", &a));
                assert!(actor.as_mut().unwrap().wait().unwrap().success());
            }
            false
        })
        .unwrap_err();
        assert!(error.contains("already exists"), "{error}");
        assert!(error.contains("Recovery is incomplete"), "{error}");
        assert_eq!(content(&a), "external");
        assert_eq!(content(&b), "B");
        assert_eq!(content(&staged_a), "A");
        assert_eq!(
            journal_phase(&journal_path).unwrap(),
            JournalPhase::Recovering
        );
        fs::remove_file(&a).unwrap();
        assert_eq!(recover(&journal_path).unwrap(), JournalPhase::RolledBack);
        assert_eq!(content(&a), "A");
        assert_eq!(content(&b), "B");
    }

    #[cfg(windows)]
    #[test]
    fn undo_restores_whole_batch_and_refuses_an_occupied_old_name() {
        let dir = TempDir::new();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.txt");
        fs::write(&a, "A").unwrap();
        fs::write(&b, "B").unwrap();
        let plan = make_plan(
            &[a.clone(), b.clone()],
            &[a.clone(), b.clone()],
            &add_text_rules("new-", crate::rename::TextPosition::Start),
        );
        let journal_path = journal(&dir);
        apply_plan(&plan, &journal_path, &CancelToken::new()).unwrap();
        undo(&journal_path).unwrap();
        assert_eq!(content(&a), "A");
        assert_eq!(content(&b), "B");
        assert_eq!(journal_phase(&journal_path).unwrap(), JournalPhase::Undone);

        let source_path = dir.path().join("occupied.txt");
        fs::write(&source_path, "original").unwrap();
        let plan = make_plan(
            &[source_path.clone()],
            &[source_path.clone()],
            &add_text_rules("renamed-", crate::rename::TextPosition::Start),
        );
        let journal_path = dir.path().join("occupied.journal");
        apply_plan(&plan, &journal_path, &CancelToken::new()).unwrap();
        let renamed = PathBuf::from(&plan.files[0].target_path);
        fs::write(&source_path, "external").unwrap();
        let error = undo(&journal_path).unwrap_err();
        assert!(error.contains("occupies the original name"), "{error}");
        assert_eq!(content(&source_path), "external");
        assert_eq!(content(&renamed), "original");
    }

    #[cfg(windows)]
    #[test]
    fn source_is_rechecked_for_size_and_modified_time_before_apply() {
        let dir = TempDir::new();
        let source_path = dir.path().join("source.txt");
        fs::write(&source_path, "old").unwrap();
        let plan = make_plan(
            &[source_path.clone()],
            &[source_path.clone()],
            &add_text_rules("new-", crate::rename::TextPosition::Start),
        );
        fs::write(&source_path, "changed size").unwrap();
        let error = apply_plan(&plan, &journal(&dir), &CancelToken::new()).unwrap_err();
        assert!(error.contains("size or modified time differs"), "{error}");
        assert_eq!(content(&source_path), "changed size");

        let plan = make_plan(
            &[source_path.clone()],
            &[source_path.clone()],
            &add_text_rules("new-", crate::rename::TextPosition::Start),
        );
        thread::sleep(Duration::from_millis(10));
        fs::write(&source_path, "same length!").unwrap();
        let error = apply_plan(&plan, &journal(&dir), &CancelToken::new()).unwrap_err();
        assert!(error.contains("size or modified time differs"), "{error}");
    }

    #[cfg(windows)]
    #[test]
    fn applies_and_undoes_a_path_longer_than_max_path() {
        fn extended_pathbuf(path: &Path) -> PathBuf {
            let wide = extended_path(path).unwrap();
            PathBuf::from(String::from_utf16(&wide[..wide.len() - 1]).unwrap())
        }

        let dir = TempDir::new();
        let mut current = dir.path().to_path_buf();
        let mut nested_dirs = Vec::new();
        for index in 0..3 {
            current =
                extended_pathbuf(&current.join(format!("segment-{index}-{}", "x".repeat(90))));
            fs::create_dir(&current).unwrap();
            nested_dirs.push(current.clone());
        }
        let source_path = current.join("long-name.txt");
        fs::write(&source_path, "long path").unwrap();
        assert!(source_path.to_string_lossy().encode_utf16().count() > 260);

        let plan = make_plan(
            &[source_path.clone()],
            &[source_path.clone()],
            &add_text_rules("renamed-", crate::rename::TextPosition::Start),
        );
        let journal_path = journal(&dir);
        apply_plan(&plan, &journal_path, &CancelToken::new()).unwrap();
        let target_path = PathBuf::from(&plan.files[0].target_path);
        assert_eq!(content(&target_path), "long path");
        undo(&journal_path).unwrap();
        assert_eq!(content(&source_path), "long path");

        fs::remove_file(&source_path).unwrap();
        for nested in nested_dirs.iter().rev() {
            fs::remove_dir(nested).unwrap();
        }
    }

    #[cfg(windows)]
    #[test]
    fn cancelling_after_n_of_m_keeps_completed_renames_and_undo_restores_them() {
        let dir = TempDir::new();
        let mut sources = Vec::new();
        for index in 0..5 {
            let path = dir.path().join(format!("file-{index}.txt"));
            fs::write(&path, format!("content-{index}")).unwrap();
            sources.push(path);
        }
        let plan = make_plan(
            &sources,
            &sources,
            &add_text_rules("new-", crate::rename::TextPosition::Start),
        );
        assert_eq!(plan.steps.len(), 5);
        let token = CancelToken::new();
        let journal_path = journal(&dir);
        let outcome = apply_plan_inner(&plan, &journal_path, &token, |step| {
            if step == 2 {
                // Cancel after 3rd file (index 2) completes.
                token.cancel();
            }
            false
        })
        .unwrap();
        assert_eq!(outcome.phase, JournalPhase::Canceled);
        assert_eq!(outcome.renamed, 3);
        assert_eq!(outcome.skipped, 2);
        assert_eq!(outcome.failed, 0);
        // First 3 renamed, rest untouched.
        for index in 0..3 {
            assert!(!sources[index].exists());
            assert_eq!(
                content(&dir.path().join(format!("new-file-{index}.txt"))),
                format!("content-{index}")
            );
        }
        for index in 3..5 {
            assert_eq!(content(&sources[index]), format!("content-{index}"));
            assert!(!dir.path().join(format!("new-file-{index}.txt")).exists());
        }
        // No temp files left.
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".nametwin-tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "temp leftovers: {leftovers:?}");
        // Journal records exact counts and undo restores the 3.
        let history = journal_history(&journal_path).unwrap();
        assert_eq!(history.phase, JournalPhase::Canceled);
        assert_eq!(history.renamed, 3);
        assert_eq!(history.skipped, 2);
        assert_eq!(history.failed, 0);
        undo(&journal_path).unwrap();
        for index in 0..5 {
            assert_eq!(content(&sources[index]), format!("content-{index}"));
            assert!(!dir.path().join(format!("new-file-{index}.txt")).exists());
        }
    }

    #[cfg(windows)]
    #[test]
    fn cancel_during_swap_completes_group_and_keeps_other_completed_renames() {
        let dir = TempDir::new();
        // Independent file C (will be renamed first in plan order? we control by plan construction)
        let c = dir.path().join("c.txt");
        fs::write(&c, "C").unwrap();
        // Swap pair a <-> b
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.txt");
        fs::write(&a, "A").unwrap();
        fs::write(&b, "B").unwrap();

        // Build plan manually: rename c independently, and swap a/b.
        // One independent file (c->new-c) plus a swap pair (a<->b).
        let rules = RenameRules {
            rules: vec![
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "c".into(),
                        replacement: "new-c".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "a".into(),
                        replacement: "__swap__".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "b".into(),
                        replacement: "a".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
                RenameRule {
                    enabled: true,
                    operation: RenameOperation::FindReplace {
                        find: "__swap__".into(),
                        replacement: "b".into(),
                        match_case: true,
                        whole_word: false,
                    },
                },
            ],
            ..RenameRules::default()
        };
        let plan = make_plan(&[c.clone(), a.clone(), b.clone()], &[c.clone(), a.clone(), b.clone()], &rules);
        // Find where the swap group starts (first step touching a or b).
        let swap_start = plan
            .steps
            .iter()
            .position(|s| {
                let p = Path::new(&plan.files[s.file_index].original_path)
                    .file_name()
                    .unwrap()
                    .to_string_lossy();
                p == "a.txt" || p == "b.txt"
            })
            .unwrap();
        let token = CancelToken::new();
        let journal_path = journal(&dir);
        let outcome = apply_plan_inner(&plan, &journal_path, &token, |step| {
            if step == swap_start {
                // Cancel during the swap group (after its first step completes).
                token.cancel();
            }
            false
        })
        .unwrap();
        assert_eq!(outcome.phase, JournalPhase::Canceled);
        // c was renamed (independent group completed before swap), swap group completed (not left half-done).
        assert_eq!(content(&dir.path().join("new-c.txt")), "C");
        assert_eq!(content(&a), "B");
        assert_eq!(content(&b), "A");
        assert_eq!(outcome.renamed, 3);
        assert_eq!(outcome.skipped, 0);
        // No temp files.
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".nametwin-tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "temp leftovers: {leftovers:?}");
        // Undo restores everything that was done.
        undo(&journal_path).unwrap();
        assert_eq!(content(&c), "C");
        assert_eq!(content(&a), "A");
        assert_eq!(content(&b), "B");
    }

    #[cfg(windows)]
    #[test]
    fn locked_file_in_batch_records_failure_and_renames_independent_files() {
        let dir = TempDir::new();
        let mut sources = Vec::new();
        for index in 0..5 {
            let path = dir.path().join(format!("file-{index}.txt"));
            fs::write(&path, format!("content-{index}")).unwrap();
            sources.push(path);
        }
        let plan = make_plan(
            &sources,
            &sources,
            &add_text_rules("new-", crate::rename::TextPosition::Start),
        );
        assert_eq!(plan.steps.len(), 5);

        // Lock the 3rd file (index 2) with another process.
        let locked_path = sources[2].clone();
        let mut child = helper_child("NAMETWIN_LOCK_FILE", &locked_path);
        let ready = PathBuf::from(format!("{}.ready", locked_path.display()));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ready.exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(ready.exists(), "lock helper did not become ready");

        let journal_path = journal(&dir);
        let outcome = apply_plan(&plan, &journal_path, &CancelToken::new()).unwrap();
        fs::write(format!("{}.release", locked_path.display()), "release").unwrap();
        assert!(child.wait().unwrap().success());

        assert_eq!(outcome.phase, JournalPhase::CompletedWithFailures);
        assert_eq!(outcome.renamed, 4);
        assert_eq!(outcome.failed, 1);
        assert_eq!(outcome.skipped, 0);
        assert_eq!(outcome.failures.len(), 1);
        assert_eq!(outcome.failures[0].file_index, 2);
        assert!(outcome.failures[0].message.contains("file is in use"), "{}", outcome.failures[0].message);

        // 4 renamed, 1 untouched.
        for index in [0usize, 1, 3, 4] {
            assert!(!sources[index].exists());
            assert_eq!(
                content(&dir.path().join(format!("new-file-{index}.txt"))),
                format!("content-{index}")
            );
        }
        assert_eq!(content(&sources[2]), "content-2");
        assert!(!dir.path().join("new-file-2.txt").exists());

        // Journal correct.
        let history = journal_history(&journal_path).unwrap();
        assert_eq!(history.phase, JournalPhase::CompletedWithFailures);
        assert_eq!(history.renamed, 4);
        assert_eq!(history.failed, 1);
        assert_eq!(history.skipped, 0);
        assert_eq!(history.failures.len(), 1);
        assert_eq!(history.failures[0].source_path, locked_path.to_string_lossy());
        assert!(history.failures[0].message.contains("file is in use"));

        // Undo restores the 4 renamed files; the failed one was never moved.
        undo(&journal_path).unwrap();
        for index in 0..5 {
            assert_eq!(content(&sources[index]), format!("content-{index}"));
            assert!(!dir.path().join(format!("new-file-{index}.txt")).exists());
        }
    }

    #[cfg(windows)]
    #[test]
    fn rename_1000_files_reports_timings() {
        let dir = TempDir::new();
        let mut paths = Vec::new();
        for index in 0..1_000 {
            let path = dir.path().join(format!("file-{index:04}.txt"));
            fs::write(&path, index.to_string()).unwrap();
            paths.push(path);
        }
        let plan = make_plan(
            &paths,
            &paths,
            &add_text_rules("renamed-", crate::rename::TextPosition::Start),
        );
        let journal_path = journal(&dir);
        let started = Instant::now();
        apply_plan(&plan, &journal_path, &CancelToken::new()).unwrap();
        let apply_time = started.elapsed();
        let started = Instant::now();
        undo(&journal_path).unwrap();
        let undo_time = started.elapsed();
        println!("1000-file transaction: apply={apply_time:?}, undo={undo_time:?}");
        assert_eq!(content(&paths[0]), "0");
        assert_eq!(content(&paths[999]), "999");
    }

    #[cfg(windows)]
    #[test]
    fn delete_journal_only_removes_the_journal_file() {
        let dir = TempDir::new();
        let source_path = dir.path().join("source.txt");
        fs::write(&source_path, "source").unwrap();
        let plan = make_plan(
            &[source_path.clone()],
            &[source_path.clone()],
            &add_text_rules("new-", crate::rename::TextPosition::Start),
        );
        let journal_path = journal(&dir);
        apply_plan(&plan, &journal_path, &CancelToken::new()).unwrap();
        delete_journal(&journal_path).unwrap();
        assert!(!journal_path.exists());
        assert_eq!(content(Path::new(&plan.files[0].target_path)), "source");
    }

    #[cfg(windows)]
    #[test]
    fn existing_journal_is_never_overwritten() {
        let dir = TempDir::new();
        let source_path = dir.path().join("source.txt");
        fs::write(&source_path, "source").unwrap();
        let plan = make_plan(
            &[source_path.clone()],
            &[source_path.clone()],
            &add_text_rules("new-", crate::rename::TextPosition::Start),
        );
        let journal_path = journal(&dir);
        fs::write(&journal_path, "user journal data").unwrap();
        let error = apply_plan(&plan, &journal_path, &CancelToken::new()).unwrap_err();
        assert!(error.contains("Could not create rename journal"), "{error}");
        assert_eq!(content(&journal_path), "user journal data");
        assert_eq!(content(&source_path), "source");
    }
}
