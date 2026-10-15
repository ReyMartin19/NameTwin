//! End-to-end coverage of the filesystem walk plus grouping, exercised
//! against a real temporary folder tree.

use std::path::{Path, PathBuf};

use nametwin_lib::grouping::build_result;
use nametwin_lib::scan::{scan_folders, CancelToken, NullProgress};
use nametwin_lib::{normalize::NoiseWords, run_scan};

struct TempTree(PathBuf);

impl TempTree {
    fn new(tag: &str) -> Self {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("nametwin-it-{tag}-{unique}"));
        std::fs::create_dir_all(&dir).unwrap();
        TempTree(dir)
    }

    fn write(&self, relative: &str) {
        let path = self.0.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, b"content").unwrap();
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn two_folders_with_reordered_names_produce_one_group_of_two() {
    let tree = TempTree::new("reorder");
    tree.write("folder1/Rey, Martin.xlsx");
    tree.write("folder2/Martin Rey.docx");

    let roots = vec![
        tree.path().join("folder1").to_string_lossy().to_string(),
        tree.path().join("folder2").to_string_lossy().to_string(),
    ];

    let result = run_scan(
        &roots,
        NoiseWords::defaults(),
        false,
        &CancelToken::new(),
        &NullProgress,
    );

    assert_eq!(result.total_files, 2);
    assert_eq!(result.exact_groups.len(), 1, "expected exactly one group");

    let group = &result.exact_groups[0];
    assert_eq!(group.key, "martin rey");
    assert_eq!(group.files.len(), 2);
    assert!(!group.low_confidence);

    let folders: Vec<&str> = group.files.iter().map(|f| f.folder.as_str()).collect();
    assert!(folders.iter().any(|f| f.ends_with("folder1")));
    assert!(folders.iter().any(|f| f.ends_with("folder2")));
}

#[test]
fn all_acceptance_filenames_group_together_across_a_tree() {
    let tree = TempTree::new("acceptance");
    tree.write("a/Rey, Martin.xlsx");
    tree.write("b/martin_rey.xlsx");
    tree.write("c/Martin Rey - Service Record (1).doc");
    tree.write("d/REY A. MARTIN Jr..docx");
    tree.write("e/Rey Martin 2023 final.docx");
    tree.write("f/Unrelated Person.xls");

    let result = run_scan(
        &[tree.path().to_string_lossy().to_string()],
        NoiseWords::defaults(),
        false,
        &CancelToken::new(),
        &NullProgress,
    );

    assert_eq!(result.total_files, 6);
    assert_eq!(result.exact_groups.len(), 1);
    assert_eq!(result.exact_groups[0].files.len(), 5);
    assert_eq!(result.exact_groups[0].key, "martin rey");
}

#[test]
fn newest_file_is_marked_by_modified_date() {
    let tree = TempTree::new("newest");
    tree.write("Rey, Martin 2020.docx");
    tree.write("Martin Rey 2024.docx");

    let older = tree.path().join("Rey, Martin 2020.docx");
    let newer = tree.path().join("Martin Rey 2024.docx");

    // Pin the timestamps so the assertion does not depend on write order.
    let base = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    let two_days = std::time::Duration::from_secs(60 * 60 * 24 * 2);
    set_modified(&older, base);
    set_modified(&newer, base + two_days);

    let result = run_scan(
        &[tree.path().to_string_lossy().to_string()],
        NoiseWords::defaults(),
        false,
        &CancelToken::new(),
        &NullProgress,
    );

    let group = &result.exact_groups[0];
    assert_eq!(group.key, "martin rey");
    assert_eq!(group.files.len(), 2);
    assert_eq!(group.files[0].name, "Martin Rey 2024.docx");
    assert!(group.files[0].is_newest);
    assert_eq!(group.files[1].name, "Rey, Martin 2020.docx");
    assert!(!group.files[1].is_newest);
}

#[test]
fn lock_files_and_system_dirs_are_never_read() {
    let tree = TempTree::new("skips");
    tree.write("Rey, Martin.xlsx");
    tree.write("~$Rey, Martin.xlsx");
    tree.write("$RECYCLE.BIN/Martin Rey.docx");
    tree.write("System Volume Information/Martin Rey.docx");
    tree.write("nested/martin_rey.xls");

    let result = run_scan(
        &[tree.path().to_string_lossy().to_string()],
        NoiseWords::defaults(),
        false,
        &CancelToken::new(),
        &NullProgress,
    );

    assert_eq!(result.exact_groups.len(), 1);
    assert_eq!(result.exact_groups[0].files.len(), 2);
    for file in &result.exact_groups[0].files {
        assert!(!file.name.starts_with("~$"));
    }
}

#[test]
fn empty_keys_land_in_unparsed() {
    let tree = TempTree::new("unparsed");
    tree.write("Service Record 2020.xlsx");
    tree.write("Rey, Martin.docx");

    let result = run_scan(
        &[tree.path().to_string_lossy().to_string()],
        NoiseWords::defaults(),
        false,
        &CancelToken::new(),
        &NullProgress,
    );

    assert_eq!(result.unparsed.len(), 1);
    assert_eq!(result.unparsed[0].name, "Service Record 2020.xlsx");
    assert_eq!(result.total_files, 2);
}

#[test]
fn long_paths_beyond_260_characters_are_read() {
    let tree = TempTree::new("long");
    // Build a path longer than the legacy MAX_PATH limit.
    let mut relative = String::new();
    for i in 0..14 {
        relative.push_str(&format!("segment-{i:02}-abcdefghijklmnop/"));
    }
    let deep = tree.path().join(relative.trim_end_matches('/'));
    std::fs::create_dir_all(&deep).unwrap();
    let file = deep.join("Rey, Martin.xlsx");
    std::fs::write(&file, b"content").unwrap();

    assert!(
        file.to_string_lossy().len() > 260,
        "test path is only {} chars",
        file.to_string_lossy().len()
    );

    let result = run_scan(
        &[tree.path().to_string_lossy().to_string()],
        NoiseWords::defaults(),
        false,
        &CancelToken::new(),
        &NullProgress,
    );

    assert_eq!(result.total_files, 1, "long-path file should be found");
    assert!(result.exact_groups.is_empty());
    assert!(result.unparsed.is_empty());
}

#[test]
fn scanning_the_same_tree_twice_gives_identical_results() {
    let tree = TempTree::new("determinism");
    for name in [
        "Rey, Martin.xlsx",
        "martin_rey.docx",
        "Alvarez, Sofia.xls",
        "sofia alvarez final.doc",
        "Madonna.xlsx",
        "Madonna.docx",
        "Service Record 2020.rtf",
    ] {
        tree.write(name);
    }

    let roots = vec![tree.path().to_string_lossy().to_string()];
    let first = run_scan(
        &roots,
        NoiseWords::defaults(),
        false,
        &CancelToken::new(),
        &NullProgress,
    );
    let second = run_scan(
        &roots,
        NoiseWords::defaults(),
        false,
        &CancelToken::new(),
        &NullProgress,
    );

    assert_eq!(first, second);
}

#[test]
fn fuzzy_groups_are_separate_from_exact_groups() {
    let tree = TempTree::new("fuzzy");
    tree.write("a/Rey, Martin.xlsx");
    tree.write("b/Martin Rey.docx");
    tree.write("c/Martina Rey.xls");
    tree.write("d/Martine Rey.xlsm");

    let roots = vec![tree.path().to_string_lossy().to_string()];

    let off = run_scan(&roots, NoiseWords::defaults(), false, &CancelToken::new(), &NullProgress);
    assert!(off.possible_groups.is_empty());
    assert_eq!(off.exact_groups.len(), 1);

    let on = run_scan(&roots, NoiseWords::defaults(), true, &CancelToken::new(), &NullProgress);
    assert_eq!(on.exact_groups.len(), 1);
    assert_eq!(on.exact_groups[0].files.len(), 2);
    // "martina rey" and "martine rey" are separate keys whose only difference
    // is one edit in a token long enough to compare, so only the fuzzy pass
    // can pair them.
    assert_eq!(on.possible_groups.len(), 1);
    assert_eq!(on.possible_groups[0].files.len(), 2);

    // Every file appears exactly once across both sections.
    let mut all: Vec<&str> = on
        .exact_groups
        .iter()
        .chain(on.possible_groups.iter())
        .flat_map(|g| g.files.iter())
        .map(|f| f.path.as_str())
        .collect();
    let total = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), total);
    assert_eq!(total, 4);
}

#[test]
fn grouping_alone_matches_a_manual_walk() {
    let tree = TempTree::new("grouponly");
    tree.write("Rey, Martin.xlsx");
    tree.write("Martin Rey.docx");

    let roots = vec![tree.path().to_string_lossy().to_string()];
    let out = scan_folders(
        &roots,
        &NoiseWords::defaults(),
        &CancelToken::new(),
        &NullProgress,
    );
    let result = build_result(out, false);

    assert_eq!(result.exact_groups.len(), 1);
    assert_eq!(result.exact_groups[0].display_name, "Martin Rey");
}

fn set_modified(path: &Path, time: std::time::SystemTime) {
    let file = std::fs::File::options()
        .write(true)
        .open(path)
        .expect("open for mtime");
    file.set_modified(time).expect("set mtime");
}
