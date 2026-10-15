//! The "Check new batch" mode: compares a new batch of files against an
//! already-cleaned main folder.
//!
//! Read-only, like the duplicate finder: the walker only reads directory
//! entries and metadata, and nothing is ever copied, moved, renamed or deleted.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use crate::grouping::{best_fuzzy_seed_per_key, derive_display_name};
use crate::model::{BatchCounts, BatchGroup, BatchResult, FileEntry, FileSource, ScanPhase};
use crate::normalize::NoiseWords;
use crate::scan::{scan_folders_in_phase, CancelToken, ProgressSink, ScanOutput, ScannedFile};

/// Compares a new batch against a main folder and reports what is new.
///
/// Both sides are walked with the same rules as the duplicate finder: the same
/// supported extensions, the same skip rules for lock, hidden and system files,
/// and the same name normalisation driven by the shared noise-word list.
///
/// # Errors
///
/// Returns a message meant for a banner when the inputs are unusable, so no
/// scan is ever started: no main folder, no batch folder, a folder that cannot
/// be found, or a batch folder that is the same as, inside, or contains the
/// main folder. The last case matters because the two scans would then report
/// the same file twice and every name would match itself.
pub fn run_check(
    main_folder: &str,
    batch_folders: &[String],
    noise: NoiseWords,
    fuzzy: bool,
    cancel: &CancelToken,
    progress: &dyn ProgressSink,
) -> Result<BatchResult, String> {
    let main_root = resolve_folder(main_folder, "main folder")?;

    if batch_folders.is_empty() {
        return Err("Choose at least one new batch folder.".to_string());
    }

    let mut batch_roots: Vec<std::path::PathBuf> = Vec::new();
    for folder in batch_folders {
        let root = resolve_folder(folder, "new batch folder")?;
        // Either nesting direction is a mistake: a batch inside main would
        // re-report main's own files, and main inside a batch would make the
        // "new" files look like main.
        if contains_or_equals(&root, &main_root) || contains_or_equals(&main_root, &root) {
            return Err(format!(
                "The new batch folder cannot be the main folder or sit inside it, and the main folder cannot sit inside a new batch folder: {}",
                folder
            ));
        }
        if batch_roots
            .iter()
            .any(|existing| contains_or_equals(&root, existing) || contains_or_equals(existing, &root))
        {
            return Err(format!(
                "Two new batch folders overlap: {}",
                folder
            ));
        }
        batch_roots.push(root);
    }

    // Canonical roots first, so the paths the walk emits are already
    // canonicalised and comparing them is enough to spot a file seen twice.
    let main_paths = vec![main_root.to_string_lossy().to_string()];
    let batch_paths: Vec<String> = batch_roots
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();

    let main_scan = scan_folders_in_phase(&main_paths, &noise, cancel, progress, ScanPhase::Main);
    let batch_scan =
        scan_folders_in_phase(&batch_paths, &noise, cancel, progress, ScanPhase::Batch);

    Ok(build_result(main_scan, batch_scan, fuzzy))
}

/// Turns the two walks into the batch result.
fn build_result(main: ScanOutput, batch: ScanOutput, fuzzy: bool) -> BatchResult {
    let main_by_key = index_by_key(main.files);
    let batch_by_key = index_by_key(batch.files);

    // A file reachable from both sides would match itself, so drop the batch
    // copy. Folders cannot overlap after validation, so this only triggers for
    // a junction or a hard link that resolves to the same path.
    let main_seen: HashSet<String> = main_by_key
        .values()
        .flatten()
        .map(|f| f.entry.path.to_lowercase())
        .collect();
    let mut batch_by_key = batch_by_key;
    for files in batch_by_key.values_mut() {
        files.retain(|f| !main_seen.contains(&f.entry.path.to_lowercase()));
    }
    batch_by_key.retain(|_, files| !files.is_empty());

    let mut match_groups: Vec<BatchGroup> = Vec::new();
    let mut possible_groups: Vec<BatchGroup> = Vec::new();
    let mut not_in_main: Vec<BatchGroup> = Vec::new();

    let mut batch_matched = 0;
    let mut batch_not_in_main = 0;

    for (key, batch_files) in &batch_by_key {
        if let Some(main_files) = main_by_key.get(key) {
            // Identical key on both sides: show every file from both, so the
            // user can see which copy is the new one.
            match_groups.push(make_group(key, main_files, batch_files));
            batch_matched += batch_files.len();
            continue;
        }

        not_in_main.push(make_group(key, &[], batch_files));
        batch_not_in_main += batch_files.len();
    }

    if fuzzy {
        // Keys that exist only in main are never shown: those are the
        // duplicates the main folder was already cleaned for.
        let main_keys: Vec<String> = main_by_key.keys().cloned().collect();
        // Only keys with no exact counterpart are fuzzy candidates. Querying
        // the ones already matched exactly would report them a second time as
        // a possible match, against the very key they matched.
        let batch_only: Vec<String> = batch_by_key
            .keys()
            .filter(|key| !main_by_key.contains_key(*key))
            .cloned()
            .collect();
        let best = best_fuzzy_seed_per_key(&main_keys, &batch_only);

        // A batch key claimed by a fuzzy match leaves "not in main".
        let mut claimed: HashSet<String> = HashSet::new();
        for (batch_key, main_key) in &best {
            if let Some(main_files) = main_by_key.get(main_key) {
                possible_groups.push(make_group(batch_key, main_files, &batch_by_key[batch_key]));
                claimed.insert(batch_key.clone());
                batch_matched += batch_by_key[batch_key].len();
            }
        }
        for key in &claimed {
            if let Some(group) = not_in_main.iter().position(|g| &g.key == key) {
                batch_not_in_main -= not_in_main[group].files.len();
                not_in_main.remove(group);
            }
        }
    }

    let unparsed_batch = batch.unparsed;
    let batch_unparsed = unparsed_batch.len();

    sort_groups(&mut match_groups);
    sort_groups(&mut possible_groups);
    sort_groups(&mut not_in_main);

    BatchResult {
        total_main_files: main_by_key.values().map(|f| f.len()).sum(),
        total_batch_files: batch_matched + batch_not_in_main + batch_unparsed,
        skipped_items: main.skipped_items + batch.skipped_items,
        match_groups,
        possible_groups,
        not_in_main,
        unparsed_batch,
        counts: BatchCounts {
            batch_matched,
            batch_not_in_main,
            batch_unparsed,
        },
    }
}

fn index_by_key(files: Vec<ScannedFile>) -> BTreeMap<String, Vec<ScannedFile>> {
    let mut by_key: BTreeMap<String, Vec<ScannedFile>> = BTreeMap::new();
    for file in files {
        by_key.entry(file.key.clone()).or_default().push(file);
    }
    by_key
}

/// Builds a group from the main files and the batch files for one key.
///
/// Files are ordered newest first (ties by size, then path), the newest is
/// badged, and `batch_newer` is set only when that newest file came from the
/// batch *and* beats every main file in the group. Copies usually keep their
/// original timestamp, so an equal date is deliberately not newer.
fn make_group(key: &str, main_files: &[ScannedFile], batch_files: &[ScannedFile]) -> BatchGroup {
    let mut entries: Vec<FileEntry> = Vec::with_capacity(main_files.len() + batch_files.len());

    for (files, source) in [
        (main_files, FileSource::Main),
        (batch_files, FileSource::Batch),
    ] {
        for file in files {
            let mut entry = file.entry.clone();
            entry.source = Some(source);
            entries.push(entry);
        }
    }

    entries.sort_by(|a, b| {
        b.modified_iso
            .cmp(&a.modified_iso)
            .then_with(|| b.size_bytes.cmp(&a.size_bytes))
            .then_with(|| a.path.cmp(&b.path))
    });

    for (index, entry) in entries.iter_mut().enumerate() {
        entry.is_newest = index == 0;
    }

    let newest = entries.first();
    let main_entries: Vec<&FileEntry> = entries
        .iter()
        .filter(|e| e.source == Some(FileSource::Main))
        .collect();

    // Only meaningful when the group actually holds a main file to beat: a
    // "not in main" group is all batch, so it can never be newer than main.
    let batch_newer = newest.is_some_and(|e| e.source == Some(FileSource::Batch))
        && !main_entries.is_empty()
        && main_entries
            .iter()
            .all(|main| newest.is_some_and(|n| n.modified_iso > main.modified_iso));

    // Same labelling rule as the duplicate finder, over both sides.
    let all: Vec<ScannedFile> = main_files
        .iter()
        .chain(batch_files.iter())
        .cloned()
        .collect();

    BatchGroup {
        display_name: derive_display_name(&all, key),
        key: key.to_string(),
        low_confidence: key.split_whitespace().count() < 2,
        batch_newer,
        files: entries,
    }
}

/// Sorts groups by display name, case-insensitively, for a stable UI order.
fn sort_groups(groups: &mut [BatchGroup]) {
    groups.sort_by(|a, b| {
        a.display_name
            .to_lowercase()
            .cmp(&b.display_name.to_lowercase())
    });
}

/// Validates and canonicalises one folder path.
fn resolve_folder(folder: &str, label: &str) -> Result<std::path::PathBuf, String> {
    if folder.trim().is_empty() {
        return Err(format!("Choose a {label} first."));
    }

    let path = Path::new(folder);
    if !path.is_dir() {
        return Err(format!("The {label} no longer exists: {folder}"));
    }

    // Canonicalising resolves `..`, short names and 8.3 aliases, so the overlap
    // checks compare the folders the user actually meant.
    path.canonicalize()
        .map_err(|e| format!("could not read the {label} {folder}: {e}"))
}

/// True when `candidate` is `root` or lives inside it.
///
/// Compares component-wise on the lowercased canonical path, so
/// `C:\Main` never matches `C:\Mainland`.
fn contains_or_equals(candidate: &Path, root: &Path) -> bool {
    let candidate = candidate.to_string_lossy().to_lowercase();
    let root = root.to_string_lossy().to_lowercase();
    if candidate == root {
        return true;
    }
    candidate
        .strip_prefix(root.trim_end_matches(['\\', '/']))
        .is_some_and(|rest| rest.starts_with(['\\', '/']))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FileKind;

    struct TempTree(std::path::PathBuf);

    /// Distinguishes temp trees created by tests running in parallel.
    ///
    /// The system clock is coarse on Windows, so the counter is what actually
    /// guarantees two concurrent tests never share a directory.
    fn unique_suffix() -> String {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        format!("{nanos}-{seq}")
    }

    impl TempTree {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "nametwin-batch-{tag}-{}",
                unique_suffix()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempTree(dir)
        }

        fn write(&self, relative: &str) {
            let path = self.0.join(relative);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(path, b"x").unwrap();
        }

        fn path(&self) -> &Path {
            &self.0
        }

        fn s(&self) -> String {
            self.0.to_string_lossy().to_string()
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn file(name: &str, key: &str, source: FileSource) -> ScannedFile {
        ScannedFile {
            key: key.to_string(),
            entry: FileEntry {
                name: name.to_string(),
                path: name.to_string(),
                folder: "C:\\x".to_string(),
                ext: "xlsx".to_string(),
                kind: FileKind::Excel,
                modified_iso: "2024-01-01T00:00:00Z".to_string(),
                size_bytes: 10,
                is_newest: false,
                source: Some(source),
            },
        }
    }

    fn output(files: Vec<ScannedFile>, unparsed: usize) -> ScanOutput {
        ScanOutput {
            files,
            unparsed: (0..unparsed)
                .map(|i| crate::model::UnparsedFile {
                    name: format!("~$u{i}.xlsx"),
                    path: format!("u{i}"),
                    folder: "C:\\x".to_string(),
                    ext: "xlsx".to_string(),
                    kind: FileKind::Excel,
                    modified_iso: "2024-01-01T00:00:00Z".to_string(),
                    size_bytes: 1,
                })
                .collect(),
            skipped_items: 0,
        }
    }

    fn sources(group: &BatchGroup, source: FileSource) -> Vec<&str> {
        group
            .files
            .iter()
            .filter(|f| f.source == Some(source))
            .map(|f| f.name.as_str())
            .collect()
    }

    /* ---------- exact matching ---------- */

    #[test]
    fn a_key_on_both_sides_becomes_one_match_group() {
        let result = build_result(
            output(vec![file("main.xlsx", "martin rey", FileSource::Main)], 0),
            output(vec![file("batch.xlsx", "martin rey", FileSource::Batch)], 0),
            false,
        );

        assert_eq!(result.match_groups.len(), 1);
        assert_eq!(result.not_in_main.len(), 0);
        assert_eq!(result.counts.batch_matched, 1);
        assert_eq!(result.counts.batch_not_in_main, 0);
        assert_eq!(sources(&result.match_groups[0], FileSource::Main), ["main.xlsx"]);
        assert_eq!(
            sources(&result.match_groups[0], FileSource::Batch),
            ["batch.xlsx"]
        );
    }

    #[test]
    fn reordered_names_across_the_two_sides_match() {
        // Normalisation is what makes these the same key, exactly as in the
        // duplicate finder: sorted tokens, noise words and copy markers gone.
        let noise = NoiseWords::defaults();
        let batch_key = crate::normalize::name_key("Rey, Martin", &noise);
        let main_key =
            crate::normalize::name_key("Martin Rey - Service Record (1)", &noise);
        assert_eq!(batch_key, main_key);

        let result = build_result(
            output(vec![file("m.xlsx", &main_key, FileSource::Main)], 0),
            output(vec![file("b.xlsx", &batch_key, FileSource::Batch)], 0),
            false,
        );

        assert_eq!(result.match_groups.len(), 1);
        assert_eq!(result.match_groups[0].key, main_key);
    }

    #[test]
    fn keys_that_exist_only_in_main_are_hidden() {
        let result = build_result(
            output(
                vec![
                    file("m1.xlsx", "martin rey", FileSource::Main),
                    file("m2.xlsx", "sofia alvarez", FileSource::Main),
                ],
                0,
            ),
            output(vec![file("b1.xlsx", "martin rey", FileSource::Batch)], 0),
            false,
        );

        // Only the one group, and no sign of the main-only key anywhere.
        assert_eq!(result.match_groups.len(), 1);
        assert_eq!(result.possible_groups.len(), 0);
        assert_eq!(result.not_in_main.len(), 0);
        assert!(result
            .match_groups
            .iter()
            .all(|g| g.key == "martin rey"));
    }

    #[test]
    fn duplicates_inside_the_batch_are_grouped_as_not_in_main() {
        let result = build_result(
            output(vec![file("m.xlsx", "someone else", FileSource::Main)], 0),
            output(
                vec![
                    file("b1.xlsx", "new person", FileSource::Batch),
                    file("b2.xlsx", "new person", FileSource::Batch),
                ],
                0,
            ),
            false,
        );

        assert_eq!(result.match_groups.len(), 0);
        assert_eq!(result.not_in_main.len(), 1);
        let group = &result.not_in_main[0];
        assert_eq!(group.files.len(), 2);
        assert_eq!(group.key, "new person");
        assert!(!group.batch_newer, "no main file to be newer than");
        assert_eq!(result.counts.batch_not_in_main, 2);
    }

    #[test]
    fn unparsed_batch_names_are_counted_separately() {
        let result = build_result(
            output(vec![file("m.xlsx", "martin rey", FileSource::Main)], 0),
            output(vec![], 3),
            false,
        );

        assert_eq!(result.unparsed_batch.len(), 3);
        assert_eq!(result.counts.batch_unparsed, 3);
        assert_eq!(result.counts.batch_matched, 0);
    }

    /* ---------- batch_newer ---------- */

    #[test]
    fn batch_newer_requires_a_strictly_newer_batch_file() {
        let newer_main = file("m.xlsx", "martin rey", FileSource::Main);
        let older_batch = file("b.xlsx", "martin rey", FileSource::Batch);
        let mut result = build_result(
            output(vec![newer_main], 0),
            output(vec![older_batch], 0),
            false,
        );

        // Batch file is older: not newer.
        result.match_groups[0].files[0].modified_iso = "2024-01-01T00:00:00Z".into();
        let group = &result.match_groups[0];
        assert_eq!(group.files[0].name, "b.xlsx", "newest first");
        assert!(!group.batch_newer);
    }

    #[test]
    fn equal_timestamps_do_not_count_as_newer() {
        let mut main = file("m.xlsx", "martin rey", FileSource::Main);
        let mut batch = file("b.xlsx", "martin rey", FileSource::Batch);
        // A copy usually keeps its date, so equal dates must not flag as newer.
        main.entry.modified_iso = "2024-05-05T10:00:00Z".into();
        batch.entry.modified_iso = "2024-05-05T10:00:00Z".into();

        let result = build_result(output(vec![main], 0), output(vec![batch], 0), false);
        assert!(!result.match_groups[0].batch_newer);
    }

    #[test]
    fn a_strictly_newer_batch_file_sets_the_flag() {
        let mut main = file("m.xlsx", "martin rey", FileSource::Main);
        let mut batch = file("b.xlsx", "martin rey", FileSource::Batch);
        main.entry.modified_iso = "2024-01-01T00:00:00Z".into();
        batch.entry.modified_iso = "2024-06-01T00:00:00Z".into();

        let result = build_result(output(vec![main], 0), output(vec![batch], 0), false);
        let group = &result.match_groups[0];
        assert!(group.batch_newer);
        assert_eq!(group.files[0].name, "b.xlsx");
        assert!(group.files[0].is_newest);
    }

    #[test]
    fn the_newest_main_file_blocks_the_flag_even_with_a_newer_batch_copy() {
        // Batch has a newer file, but the group also holds a main file that is
        // newer still, so the newest overall is a main file.
        let mut main = file("m.xlsx", "martin rey", FileSource::Main);
        let mut batch = file("b.xlsx", "martin rey", FileSource::Batch);
        main.entry.modified_iso = "2024-09-01T00:00:00Z".into();
        batch.entry.modified_iso = "2024-06-01T00:00:00Z".into();

        let result = build_result(output(vec![main], 0), output(vec![batch], 0), false);
        assert!(!result.match_groups[0].batch_newer);
    }

    /* ---------- fuzzy ---------- */

    #[test]
    fn fuzzy_pairs_a_batch_key_with_a_near_main_key() {
        // "martinez" and "martines" are one edit apart and both clear the
        // five-character minimum, so the predicate accepts them.
        let result = build_result(
            output(vec![file("m.xlsx", "rey martinez", FileSource::Main)], 0),
            output(vec![file("b.xlsx", "rey martines", FileSource::Batch)], 0),
            true,
        );

        assert_eq!(result.possible_groups.len(), 1);
        assert_eq!(result.not_in_main.len(), 0, "moved out of not in main");
        assert_eq!(result.possible_groups[0].key, "rey martines");
        assert_eq!(result.counts.batch_matched, 1);
        assert_eq!(result.counts.batch_not_in_main, 0);
    }

    #[test]
    fn fuzzy_off_leaves_a_near_match_in_not_in_main() {
        let result = build_result(
            output(vec![file("m.xlsx", "rey martinez", FileSource::Main)], 0),
            output(vec![file("b.xlsx", "rey martines", FileSource::Batch)], 0),
            false,
        );

        assert_eq!(result.possible_groups.len(), 0);
        assert_eq!(result.not_in_main.len(), 1);
        assert_eq!(result.counts.batch_not_in_main, 1);
    }

    #[test]
    fn fuzzy_ignores_batch_keys_that_already_matched_exactly() {
        let result = build_result(
            output(vec![file("m.xlsx", "rey martinez", FileSource::Main)], 0),
            output(
                vec![
                    file("b1.xlsx", "rey martinez", FileSource::Batch),
                    file("b2.xlsx", "rey martines", FileSource::Batch),
                ],
                0,
            ),
            true,
        );

        assert_eq!(result.match_groups.len(), 1);
        assert_eq!(result.possible_groups.len(), 1);
        assert_eq!(result.not_in_main.len(), 0);
        assert_eq!(result.counts.batch_matched, 2);
    }

    #[test]
    fn fuzzy_never_chains_through_an_intermediate_key() {
        // "martine" is one edit from both "martin" and "martinn". A chaining
        // implementation would merge all three into one group. Comparing the
        // batch key with main keys directly keeps it to a single main key.
        let result = build_result(
            output(
                vec![
                    file("m1.xlsx", "martin", FileSource::Main),
                    file("m2.xlsx", "martinn", FileSource::Main),
                ],
                0,
            ),
            output(vec![file("b.xlsx", "martine", FileSource::Batch)], 0),
            true,
        );

        assert_eq!(result.possible_groups.len(), 1);
        let group = &result.possible_groups[0];
        assert_eq!(group.key, "martine");
        // Both main keys are one edit away, so the tie goes to the
        // lexicographically smaller key and the other main file stays out.
        assert_eq!(sources(group, FileSource::Main), ["m1.xlsx"]);
        assert_eq!(sources(group, FileSource::Batch), ["b.xlsx"]);
        assert!(group.low_confidence, "single-token keys are low confidence");
    }

    #[test]
    fn fuzzy_prefers_the_closest_main_key_over_an_earlier_one() {
        // "martine" is one edit from "martines" and two from "martins"; the
        // nearest must win even though the farther key sorts first.
        let result = build_result(
            output(
                vec![
                    file("m1.xlsx", "rey martins", FileSource::Main),
                    file("m2.xlsx", "rey martines", FileSource::Main),
                ],
                0,
            ),
            output(vec![file("b.xlsx", "rey martine", FileSource::Batch)], 0),
            true,
        );

        assert_eq!(result.possible_groups.len(), 1);
        assert_eq!(
            sources(&result.possible_groups[0], FileSource::Main),
            ["m2.xlsx"],
            "the closer main key wins"
        );
    }

    #[test]
    fn short_tokens_still_have_to_match_exactly_in_batch_mode() {
        // "reyn" is under the five-character minimum, so it is not a candidate
        // however close it looks.
        let result = build_result(
            output(vec![file("m.xlsx", "rey martin", FileSource::Main)], 0),
            output(vec![file("b.xlsx", "reyn martin", FileSource::Batch)], 0),
            true,
        );

        assert_eq!(result.possible_groups.len(), 0);
        assert_eq!(result.not_in_main.len(), 1);
    }

    /* ---------- validation ---------- */

    #[test]
    fn rejects_a_batch_folder_inside_the_main_folder() {
        let tree = TempTree::new("inside");
        tree.write("main/a.xlsx");
        tree.write("main/batch/b.xlsx");
        let main = tree.path().join("main");
        let batch = tree.path().join("main").join("batch");

        let error = run_check(
            &main.to_string_lossy(),
            &[batch.to_string_lossy().to_string()],
            NoiseWords::defaults(),
            false,
            &CancelToken::new(),
            &crate::scan::NullProgress,
        )
        .unwrap_err();

        assert!(error.contains("cannot be the main folder"), "{error}");
    }

    #[test]
    fn rejects_a_batch_folder_that_contains_the_main_folder() {
        // The whole tree is the batch folder, so the main folder sits inside it.
        let tree = TempTree::new("contains");
        tree.write("main/a.xlsx");
        tree.write("main/batch/b.xlsx");
        let main = tree.path().join("main");

        let error = run_check(
            &main.to_string_lossy(),
            &[tree.s()],
            NoiseWords::defaults(),
            false,
            &CancelToken::new(),
            &crate::scan::NullProgress,
        )
        .unwrap_err();

        assert!(error.contains("cannot be the main folder"), "{error}");
        assert!(error.contains("main folder cannot sit inside"), "{error}");
    }

    #[test]
    fn rejects_the_main_folder_itself_as_a_batch_folder() {
        let tree = TempTree::new("same");
        tree.write("main/a.xlsx");
        let main = tree.path().join("main");

        let error = run_check(
            &main.to_string_lossy(),
            &[main.to_string_lossy().to_string()],
            NoiseWords::defaults(),
            false,
            &CancelToken::new(),
            &crate::scan::NullProgress,
        )
        .unwrap_err();

        assert!(error.contains("cannot be the main folder"), "{error}");
    }

    #[test]
    fn rejects_overlapping_batch_folders() {
        let tree = TempTree::new("overlap-batches");
        tree.write("one/a.xlsx");
        tree.write("one/two/b.xlsx");

        let error = run_check(
            &tree.s(),
            &[
                tree.path().join("one").to_string_lossy().to_string(),
                tree.path().join("one").join("two").to_string_lossy().to_string(),
            ],
            NoiseWords::defaults(),
            false,
            &CancelToken::new(),
            &crate::scan::NullProgress,
        )
        .unwrap_err();

        assert!(error.contains("overlap"), "{error}");
    }

    #[test]
    fn requires_a_main_folder_and_a_batch_folder() {
        let tree = TempTree::new("missing-inputs");
        tree.write("main/a.xlsx");
        let main = tree.path().join("main");

        let no_main = run_check(
            "  ",
            &[tree.s()],
            NoiseWords::defaults(),
            false,
            &CancelToken::new(),
            &crate::scan::NullProgress,
        )
        .unwrap_err();
        assert!(no_main.contains("main folder"), "{no_main}");

        let no_batch = run_check(
            &main.to_string_lossy(),
            &[],
            NoiseWords::defaults(),
            false,
            &CancelToken::new(),
            &crate::scan::NullProgress,
        )
        .unwrap_err();
        assert!(no_batch.contains("batch folder"), "{no_batch}");
    }

    #[test]
    fn rejects_a_main_folder_that_does_not_exist() {
        let error = run_check(
            "C:\\nametwin\\definitely\\not\\here",
            &[TempTree::new("gone").s()],
            NoiseWords::defaults(),
            false,
            &CancelToken::new(),
            &crate::scan::NullProgress,
        )
        .unwrap_err();

        assert!(error.contains("no longer exists"), "{error}");
    }

    #[test]
    fn sibling_folders_with_a_shared_prefix_are_not_treated_as_overlapping() {
        // `C:\Main` and `C:\Mainland` must not be confused for one another.
        let main = Path::new("C:\\Main");
        assert!(!contains_or_equals(Path::new("C:\\Mainland"), main));
        assert!(contains_or_equals(Path::new("C:\\Main\\sub"), main));
        assert!(contains_or_equals(Path::new("C:\\MAIN"), main));
    }

    /* ---------- files seen on both sides ---------- */

    #[test]
    fn excludes_a_file_that_appears_in_both_scans() {
        // Same path on both sides: it must not match itself.
        let mut main = file("C:\\shared\\a.xlsx", "martin rey", FileSource::Main);
        let mut batch = file("C:\\shared\\a.xlsx", "martin rey", FileSource::Batch);
        main.entry.path = "C:\\shared\\a.xlsx".into();
        batch.entry.path = "C:\\shared\\a.xlsx".into();

        let result = build_result(output(vec![main], 0), output(vec![batch], 0), false);

        assert_eq!(result.match_groups.len(), 0, "must not match itself");
        assert_eq!(result.not_in_main.len(), 0, "and is not reported as new");
        assert_eq!(result.counts.batch_matched, 0);
        assert_eq!(result.counts.batch_not_in_main, 0);
    }

    #[test]
    fn a_file_present_only_in_main_stays_out_of_the_batch_totals() {
        let result = build_result(
            output(
                vec![
                    file("C:\\m\\a.xlsx", "martin rey", FileSource::Main),
                    file("C:\\m\\b.xlsx", "martin rey", FileSource::Main),
                ],
                0,
            ),
            output(vec![], 0),
            false,
        );

        assert_eq!(result.total_main_files, 2);
        assert_eq!(result.total_batch_files, 0);
    }

    /* ---------- filesystem end to end ---------- */

    #[test]
    fn reads_two_real_folders_without_touching_them() {
        let tree = TempTree::new("e2e");
        tree.write("main/Rey, Martin.xlsx");
        tree.write("main/Sofia Alvarez.docx");
        tree.write("batch/Martin Rey - Service Record (1).docx");
        tree.write("batch/New Person.xlsx");
        tree.write("batch/New Person (2).xlsx");
        tree.write("batch/~$lock.xlsx");

        let main = tree.path().join("main");
        let batch = tree.path().join("batch");
        let before = std::fs::read_dir(&batch).unwrap().count();

        let result = run_check(
            &main.to_string_lossy(),
            &[batch.to_string_lossy().to_string()],
            NoiseWords::defaults(),
            false,
            &CancelToken::new(),
            &crate::scan::NullProgress,
        )
        .unwrap();

        assert_eq!(result.total_main_files, 2);
        assert_eq!(result.total_batch_files, 3, "the ~$ lock file is skipped");
        assert_eq!(result.match_groups.len(), 1, "Rey/Martin on both sides");
        assert_eq!(result.match_groups[0].key, "martin rey");
        assert_eq!(result.not_in_main.len(), 1, "New Person, twice");
        assert_eq!(result.not_in_main[0].files.len(), 2);
        assert_eq!(result.counts.batch_matched, 1);
        assert_eq!(result.counts.batch_not_in_main, 2);
        assert_eq!(result.counts.batch_unparsed, 0);

        // Read-only: nothing appeared, vanished or changed.
        assert_eq!(std::fs::read_dir(&batch).unwrap().count(), before);
        assert!(main.join("Rey, Martin.xlsx").exists());
    }

    #[test]
    fn reports_the_phase_of_each_side() {
        use std::sync::Mutex;

        #[derive(Default)]
        struct Recorder(Mutex<Vec<ScanPhase>>);
        impl ProgressSink for Recorder {
            fn emit(&self, progress: crate::model::ScanProgress) {
                self.0.lock().unwrap().push(progress.phase);
            }
        }

        let tree = TempTree::new("phase");
        tree.write("main/a.xlsx");
        tree.write("batch/b.xlsx");
        let recorder = Recorder::default();

        run_check(
            &tree.path().join("main").to_string_lossy(),
            &[tree.path().join("batch").to_string_lossy().to_string()],
            NoiseWords::defaults(),
            false,
            &CancelToken::new(),
            &recorder,
        )
        .unwrap();

        let phases = recorder.0.lock().unwrap();
        assert!(phases.contains(&ScanPhase::Main), "main phase reported");
        assert!(phases.contains(&ScanPhase::Batch), "batch phase reported");
    }

    #[test]
    fn honours_cancellation() {
        let tree = TempTree::new("cancel");
        for i in 0..20 {
            tree.write(&format!("main/Person Number {i}.docx"));
        }
        tree.write("batch/a.xlsx");

        let cancel = CancelToken::new();
        cancel.cancel();

        let result = run_check(
            &tree.path().join("main").to_string_lossy(),
            &[tree.path().join("batch").to_string_lossy().to_string()],
            NoiseWords::defaults(),
            false,
            &cancel,
            &crate::scan::NullProgress,
        )
        .unwrap();

        assert_eq!(result.total_main_files, 0);
        assert_eq!(result.total_batch_files, 0);
    }
}
