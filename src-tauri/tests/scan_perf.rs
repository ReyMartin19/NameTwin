//! Dev-only performance harness. Ignored by default so it never slows down a
//! normal test run.
//!
//! Generates a synthetic tree of empty files with reordered names, scans it,
//! and reports how long the walk plus grouping took.
//!
//! ```text
//! cargo test --test scan_perf -- --ignored --nocapture
//! ```
//!
//! Environment overrides:
//!
//! - `NAMETWIN_PERF_COUNT`  number of files to generate (default 50000)
//! - `NAMETWIN_PERF_DIR`    scan an existing tree instead of generating one
//! - `NAMETWIN_PERF_FUZZY`  set to `1` to also enable fuzzy matching
//! - `NAMETWIN_PERF_SINGLETONS` set to `1` to give every file its own person,
//!   producing the worst case for fuzzy clustering
//! - `NAMETWIN_PERF_KEEP`   set to `1` to leave the generated tree on disk

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use nametwin_lib::normalize::NoiseWords;
use nametwin_lib::run_scan;
use nametwin_lib::scan::{CancelToken, NullProgress};

/// Roughly how many files each synthetic person gets. Three keeps the tree
/// realistic: mostly exact groups, with a minority of single-file names.
const FILES_PER_PERSON: usize = 3;

/// Folders the tree is spread across, so the walker has real directory work.
const FOLDERS: usize = 200;

const FIRST_NAMES: [&str; 40] = [
    "Martin", "Sofia", "Alvarez", "Madonna", "Jonathan", "Beatrice", "Kwame", "Ingrid",
    "Rafael", "Yuki", "Priya", "Omar", "Lena", "Tomas", "Amara", "Felix", "Nadia", "Hugo",
    "Camila", "Dimitri", "Aisha", "Bruno", "Chloe", "Emeka", "Farida", "Gustav", "Helena",
    "Ivan", "Jasmine", "Karim", "Lucia", "Marek", "Noor", "Olga", "Pablo", "Quentin",
    "Rosa", "Sven", "Tariq", "Ursula",
];

const LAST_NAMES: [&str; 40] = [
    "Rey", "Martinez", "Alvarez", "Lopez", "Chen", "Nguyen", "Okafor", "Anderson", "Silva",
    "Yamamoto", "Patel", "Haddad", "Novak", "Petrov", "Mensah", "Fischer", "Karlsson",
    "Delacroix", "Rossi", "Kowalski", "Andersson", "Duarte", "Fernandes", "Weber", "Moreau",
    "Bianchi", "Sanchez", "Ramirez", "Torres", "Flores", "Rivera", "Gomez", "Diaz", "Reyes",
    "Cruz", "Ortiz", "Morales", "Jimenez", "Ruiz", "Vargas",
];

const NOISE_PHRASES: [&str; 6] = [
    "Service Record", "final", "copy", "scanned", "updated", "new",
];

/// A third name part. The first 40x40 pool alone only yields 1,600 distinct
/// keys, which is not enough to stress the result list; adding a compound
/// surname multiplies that to roughly 17,600 distinct names.
const COMPOUND_NAMES: [&str; 10] = [
    "Alonso", "Briggs", "Castillo", "Delgado", "Ellis", "Fuentes", "Gallagher", "Holt",
    "Ibarra", "Jansen",
];

const EXTENSIONS: [&str; 5] = ["xlsx", "doc", "docx", "xls", "csv"];

/// Small deterministic generator, so two runs produce the same tree.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }

    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() as usize) % bound
    }
}

/// The name parts for the person at `index`, walking the pools so every
/// combination is distinct until they wrap.
fn person_parts(index: usize) -> (&'static str, Option<&'static str>, &'static str) {
    let first = FIRST_NAMES[index % FIRST_NAMES.len()];
    let last = LAST_NAMES[(index / FIRST_NAMES.len()) % LAST_NAMES.len()];
    let slot = index / (FIRST_NAMES.len() * LAST_NAMES.len());
    let compound = if slot == 0 {
        None
    } else {
        Some(COMPOUND_NAMES[(slot - 1) % COMPOUND_NAMES.len()])
    };
    (first, compound, last)
}

/// Renders one person's name in one of several realistic orderings.
///
/// Most orderings normalise to the same key. The variants that drop or shorten
/// the middle part land on a different key, exactly as they would with real
/// records.
fn reordered_name(rng: &mut Rng, first: &str, compound: Option<&str>, last: &str) -> String {
    match compound {
        Some(middle) => match rng.below(4) {
            0 => format!("{last}, {first} {middle}"),
            1 => format!("{first} {middle} {last}"),
            2 => format!(
                "{} {} {}",
                first.to_uppercase(),
                middle.to_uppercase(),
                last.to_uppercase()
            ),
            // Middle omitted: a genuinely different key, not a group member.
            _ => format!("{first} {last}"),
        },
        None => {
            let initial = char::from(b'A' + (rng.below(26) as u8));
            match rng.below(4) {
                0 => format!("{last}, {first}"),
                1 => format!("{first} {last}"),
                // A single-letter initial is dropped, so this still matches.
                2 => format!("{first} {initial} {last}"),
                _ => format!("{} {}", last.to_uppercase(), first.to_uppercase()),
            }
        }
    }
}

/// Creates the synthetic tree and returns the root.
///
/// With `singleton_mode` every file gets its own person, so no key repeats and
/// every file is a singleton key. That is the worst case for fuzzy clustering,
/// which only ever looks at singleton keys.
fn generate(root: &Path, count: usize, singleton_mode: bool) -> std::io::Result<()> {
    let mut rng = Rng::new(0x5eed);
    // Per folder, so a reordered name that repeats inside one folder gets a
    // "(n)" suffix instead of colliding on disk. The suffix is a dropped token,
    // so grouping is unaffected.
    let mut used: HashSet<PathBuf> = HashSet::new();
    let mut written = 0usize;

    for folder_index in 0..FOLDERS {
        std::fs::create_dir_all(root.join(format!("box-{folder_index:03}")))?;
    }

    while written < count {
        let per_person = if singleton_mode { 1 } else { FILES_PER_PERSON };
        let person = written / per_person;
        let (first, compound, last) = person_parts(person);

        let mut name = reordered_name(&mut rng, first, compound, last);
        if rng.below(3) == 0 {
            name = format!("{name} {}", NOISE_PHRASES[rng.below(NOISE_PHRASES.len())]);
        }
        let ext = EXTENSIONS[rng.below(EXTENSIONS.len())];
        let file_name = format!("{name}.{ext}");

        let folder = root.join(format!("box-{:03}", written % FOLDERS));
        let mut path = folder.join(&file_name);
        let mut suffix = 1;
        while !used.insert(path.clone()) {
            path = folder.join(format!("{name} ({suffix}).{ext}"));
            suffix += 1;
        }

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, b"")?;
        written += 1;
    }

    Ok(())
}

struct Tree(PathBuf);

impl Drop for Tree {
    fn drop(&mut self) {
        if std::env::var("NAMETWIN_PERF_KEEP").as_deref() == Ok("1") {
            eprintln!("keeping generated tree at {}", self.0.display());
            return;
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn count_files(dir: &Path) -> (usize, usize) {
    let mut files = 0;
    let mut folders = 0;
    let mut stack = vec![dir.to_path_buf()];

    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            match entry.file_type() {
                Ok(t) if t.is_dir() => {
                    folders += 1;
                    stack.push(entry.path());
                }
                Ok(t) if t.is_file() => files += 1,
                _ => {}
            }
        }
    }

    (files, folders)
}

fn run_case(label: &str, roots: &[String], fuzzy: bool) -> (usize, usize, usize, u128) {
    let started = Instant::now();
    let result = run_scan(
        roots,
        NoiseWords::defaults(),
        fuzzy,
        &CancelToken::new(),
        &NullProgress,
    );
    let elapsed_ms = started.elapsed().as_millis();

    eprintln!(
        "{label:<22} files={:<7} exact_groups={:<7} possible={:<7} unparsed={:<6} skipped={:<6} {elapsed_ms} ms",
        result.total_files,
        result.exact_groups.len(),
        result.possible_groups.len(),
        result.unparsed.len(),
        result.skipped_items,
    );

    (
        result.total_files,
        result.exact_groups.len(),
        result.possible_groups.len(),
        elapsed_ms,
    )
}

#[test]
#[ignore = "dev-only performance harness; run with --ignored --nocapture"]
fn reports_scan_and_grouping_time() {
    let singleton_mode = std::env::var("NAMETWIN_PERF_SINGLETONS").as_deref() == Ok("1");
    let count: usize = std::env::var("NAMETWIN_PERF_COUNT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(if singleton_mode { 17_600 } else { 50_000 });

    let (root, _guard) = match std::env::var("NAMETWIN_PERF_DIR") {
        Ok(dir) if !dir.is_empty() => {
            let root = PathBuf::from(dir);
            assert!(root.is_dir(), "NAMETWIN_PERF_DIR is not a directory: {}", root.display());
            eprintln!("scanning existing tree {}", root.display());
            (root, None)
        }
        _ => {
            let root = std::env::temp_dir().join(format!(
                "nametwin-perf-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));

            let started = Instant::now();
            generate(&root, count, singleton_mode).expect("could not generate the synthetic tree");
            let (files, folders) = count_files(&root);
            eprintln!(
                "generated {} files ({} singleton person(s)) in {} folders under {} in {} ms",
                files,
                if singleton_mode { "yes" } else { "no" },
                folders,
                root.display(),
                started.elapsed().as_millis()
            );

            // Build the guard before moving `root` into the tuple: tuple
            // fields are evaluated left to right.
            let guard = Tree(root.clone());
            (root, Some(guard))
        }
    };

    let roots = vec![root.to_string_lossy().to_string()];

    eprintln!("--- scan + grouping ---");
    let (files, exact, _possible, scan_ms) = run_case("fuzzy off", &roots, false);

    let mut fuzzy_ms = None;
    if std::env::var("NAMETWIN_PERF_FUZZY").as_deref() == Ok("1") {
        let (_, _, possible, ms) = run_case("fuzzy on", &roots, true);
        eprintln!("fuzzy produced {possible} possible groups");
        fuzzy_ms = Some(ms);
    } else {
        eprintln!("(set NAMETWIN_PERF_FUZZY=1 to also time fuzzy matching)");
    }

    eprintln!(
        "--- summary: {files} files, {exact} exact groups, fuzzy-off scan {scan_ms} ms{}",
        fuzzy_ms
            .map(|ms| format!(", fuzzy-on scan {ms} ms"))
            .unwrap_or_default()
    );

    assert!(files > 0, "the scan found no files; the fixture is wrong");
    if !singleton_mode {
        assert!(exact > 0, "the scan found no groups; the fixture is wrong");
    }
}
