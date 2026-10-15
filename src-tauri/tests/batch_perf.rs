//! Dev-only performance harness for the batch check. Ignored by default so it
//! never slows down a normal test run.
//!
//! Generates two separate trees — a main folder and a new batch — then reports
//! how long the two walks, the grouping and the fuzzy matching took. This is
//! the shape the feature is specified against: a large cleaned main folder and
//! a much smaller new batch, fuzzy matching on.
//!
//! ```text
//! cargo test --test batch_perf -- --ignored --nocapture
//! ```
//!
//! Environment overrides:
//!
//! - `NAMETWIN_PERF_MAIN`    main files to generate (default 50000)
//! - `NAMETWIN_PERF_BATCH`   batch files to generate (default 5000)
//! - `NAMETWIN_PERF_KEEP`    set to `1` to leave the generated trees on disk

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use nametwin_lib::batch::run_check;
use nametwin_lib::normalize::NoiseWords;
use nametwin_lib::scan::CancelToken;

/// Folders each tree is spread across, so the walker has real directory work.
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

/// A third name part. The 40x40 pool alone only yields 1,600 distinct keys,
/// which is too few to stress the fuzzy index; the compound multiplies it.
const COMPOUND_NAMES: [&str; 10] = [
    "Alonso", "Briggs", "Castillo", "Delgado", "Ellis", "Fuentes", "Gallagher", "Holt",
    "Ibarra", "Jansen",
];

/// Names that appear in no main file at all, so a batch entry built from these
/// shares no token with the main folder and genuinely cannot be matched,
/// however generous the fuzzy matching is.
const FRESH_FIRST_NAMES: [&str; 20] = [
    "Zsofia", "Mateus", "Anneliese", "Rafaelito", "Chibueze", "Yolanda", "Sanjay", "Beatriz",
    "Gunnar", "Leilani", "Osvaldo", "Thandiwe", "Milos", "Anushka", "Rocendo", "Halima",
    "Bogdan", "Isolde", "Kwabena", "Xiomara",
];

const FRESH_LAST_NAMES: [&str; 20] = [
    "Boucher", "Ekstrom", "Vandermeer", "Achterberg", "Bourassa", "Castellanos", "Duyvesteyn",
    "Eichenwald", "Fontaine", "Grimaldi", "Hollowell", "Ivanova", "Jaskolski", "Kristiansen",
    "Lauterbach", "Montanari", "Nyberg", "Ostrowski", "Pellegrini", "Ruizmal",
];

const NOISE_PHRASES: [&str; 6] = [
    "Service Record", "final", "copy", "scanned", "updated", "new",
];

const EXTENSIONS: [&str; 5] = ["xlsx", "doc", "docx", "xls", "csv"];

/// Small deterministic generator, so two runs produce the same trees.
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

/// A person name, with the same parts for a given `index` in both trees, which
/// is what lets the batch side line up with the main side.
///
/// The compound surname opens up more distinct keys than the 40x40 first/last
/// pool alone, so the fuzzy index has a realistic number of seeds.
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

/// Renders one person's name in one of several realistic orderings, dropping
/// the compound part often enough that both two- and three-token keys exist.
fn person_name(rng: &mut Rng, index: usize) -> String {
    let (first, compound, last) = person_parts(index);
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
            // Compound omitted: a different key, not a match.
            _ => format!("{first} {last}"),
        },
        None => match rng.below(4) {
            0 => format!("{last}, {first}"),
            1 => format!("{first} {last}"),
            2 => {
                let initial = char::from(b'A' + (rng.below(26) as u8));
                format!("{first} {initial} {last}")
            }
            _ => format!("{} {}", last.to_uppercase(), first.to_uppercase()),
        },
    }
}

/// Renders one person's file name, with a noise phrase now and then.
fn file_name(rng: &mut Rng, index: usize) -> String {
    let name = person_name(rng, index);
    let name = if rng.below(3) == 0 {
        format!("{name} {}", NOISE_PHRASES[rng.below(NOISE_PHRASES.len())])
    } else {
        name
    };
    format!("{name}.{}", EXTENSIONS[rng.below(EXTENSIONS.len())])
}

/// A case-folded key for the uniqueness check.
///
/// NTFS is case-insensitive, so `Rey, Martin` and `REY, MARTIN` name the same
/// file. A case-sensitive set would let both through and the second write would
/// silently overwrite the first, leaving fewer files on disk than written.
fn path_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// Writes `count` files, one per person starting at `person_base`.
///
/// Returns how many files were written, so the caller can check the fixture
/// actually produced the size the measurement is meant to be about.
fn generate(
    root: &Path,
    count: usize,
    person_base: usize,
    rng: &mut Rng,
) -> std::io::Result<usize> {
    for folder_index in 0..FOLDERS {
        std::fs::create_dir_all(root.join(format!("box-{folder_index:03}")))?;
    }

    let mut used: HashSet<String> = HashSet::new();
    let mut written = 0usize;

    for offset in 0..count {
        let stem = file_name(rng, person_base + offset);
        let ext = stem.rsplit('.').next().unwrap_or("xlsx");
        let name = stem.trim_end_matches(&format!(".{ext}"));

        let folder = root.join(format!("box-{:03}", offset % FOLDERS));
        let mut path = folder.join(&stem);
        let mut suffix = 1;
        while !used.insert(path_key(&path)) {
            path = folder.join(format!("{name} ({suffix}).{ext}"));
            suffix += 1;
        }

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, b"")?;
        written += 1;
    }

    Ok(written)
}

/// Writes the batch tree, mixing the three outcomes a real batch produces: an
/// exact repeat, a near miss that only fuzzy matching will pair, and a name
/// the main folder has never seen.
///
/// Every third entry uses a name pool that appears in no main file, so those
/// stay in "not in main" and the test can prove fuzzy matching did not invent
/// a match for them.
fn generate_batch(root: &Path, count: usize, rng: &mut Rng) -> std::io::Result<usize> {
    for folder_index in 0..FOLDERS {
        std::fs::create_dir_all(root.join(format!("box-{folder_index:03}")))?;
    }

    let mut used: HashSet<String> = HashSet::new();
    let mut written = 0usize;

    for offset in 0..count {
        let stem = match offset % 3 {
            // Exact repeat of a main name, for a person that has a main file.
            0 => person_name(rng, offset),
            // One character changed on a long surname. The fuzzy predicate
            // needs every token under five characters to match exactly, so a
            // long surname is what makes this a real near miss.
            1 => {
                let (first, _compound, last) = person_parts(offset);
                if last.chars().count() >= 6 {
                    let mut chars: Vec<char> = last.chars().collect();
                    let last_index = chars.len() - 1;
                    chars[last_index] = if chars[last_index] == 's' { 'n' } else { 's' };
                    let missed: String = chars.into_iter().collect();
                    format!("{first} {missed}")
                } else {
                    person_name(rng, offset)
                }
            }
            // A person the main folder has never seen.
            _ => {
                let first = FRESH_FIRST_NAMES[offset % FRESH_FIRST_NAMES.len()];
                let last = FRESH_LAST_NAMES[offset % FRESH_LAST_NAMES.len()];
                match rng.below(3) {
                    0 => format!("{last}, {first}"),
                    1 => format!("{first} {last}"),
                    _ => format!("{} {}", first.to_uppercase(), last.to_uppercase()),
                }
            }
        };

        let ext = EXTENSIONS[rng.below(EXTENSIONS.len())];
        let folder = root.join(format!("box-{:03}", offset % FOLDERS));
        let mut path = folder.join(format!("{stem}.{ext}"));
        let mut suffix = 1;
        while !used.insert(path_key(&path)) {
            path = folder.join(format!("{stem} ({suffix}).{ext}"));
            suffix += 1;
        }

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, b"")?;
        written += 1;
    }

    Ok(written)
}

struct Tree(PathBuf);

impl Drop for Tree {
    fn drop(&mut self) {
        if std::env::var("NAMETWIN_PERF_KEEP").as_deref() == Ok("1") {
            eprintln!("keeping generated trees under {}", self.0.display());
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

struct Timings {
    total_ms: u128,
    match_groups: usize,
    possible_groups: usize,
    not_in_main: usize,
    unparsed: usize,
    batch_matched: usize,
    /// Keys of the possible groups, kept so the test can check none of them is
    /// a name that could not possibly have matched.
    possible_keys: Vec<String>,
}

/// Runs one case twice and reports the second.
///
/// The first walk reads 50,000 files off disk, so it measures the filesystem
/// cache filling up rather than the work being compared. Discarding it makes
/// the fuzzy-on and fuzzy-off numbers genuinely comparable, which they are not
/// otherwise: run cold-then-warm and the warm case can look faster than the
/// cold one no matter how much work it does.
fn run_case(label: &str, main: &str, batch: &str, fuzzy: bool) -> Timings {
    let run = || {
        let started = Instant::now();
        let result = run_check(
            main,
            &[batch.to_string()],
            NoiseWords::defaults(),
            fuzzy,
            &CancelToken::new(),
            &nametwin_lib::scan::NullProgress,
        )
        .expect("batch check failed");
        (started.elapsed().as_millis(), result)
    };

    run();
    let (total_ms, result) = run();

    eprintln!(
        "{label:<22} match={:<7} possible={:<7} new={:<7} unparsed={:<6} matched_files={:<7} {total_ms} ms (warm)",
        result.match_groups.len(),
        result.possible_groups.len(),
        result.not_in_main.len(),
        result.unparsed_batch.len(),
        result.counts.batch_matched,
    );

    Timings {
        total_ms,
        match_groups: result.match_groups.len(),
        possible_groups: result.possible_groups.len(),
        not_in_main: result.not_in_main.len(),
        unparsed: result.unparsed_batch.len(),
        batch_matched: result.counts.batch_matched,
        possible_keys: result
            .possible_groups
            .iter()
            .map(|g| g.key.clone())
            .collect(),
    }
}

#[test]
#[ignore = "dev-only performance harness; run with --ignored --nocapture"]
fn reports_batch_check_time_with_fuzzy_matching() {
    let main_count: usize = std::env::var("NAMETWIN_PERF_MAIN")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(50_000);
    let batch_count: usize = std::env::var("NAMETWIN_PERF_BATCH")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5_000);

    let root = std::env::temp_dir().join(format!(
        "nametwin-batch-perf-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let main_root = root.join("main");
    let batch_root = root.join("new batch");

    let mut rng = Rng::new(0x5eed);
    let started = Instant::now();
    let main_written =
        generate(&main_root, main_count, 0, &mut rng).expect("could not generate the main tree");
    let batch_written =
        generate_batch(&batch_root, batch_count, &mut rng).expect("could not generate the batch tree");
    let (main_files, main_folders) = count_files(&main_root);
    let (batch_files, _) = count_files(&batch_root);
    eprintln!(
        "generated {main_files} main files in {main_folders} folders and {batch_files} batch files in {} ms",
        started.elapsed().as_millis()
    );
    assert_eq!(
        main_written, main_files,
        "the main tree wrote {main_written} files but only {main_files} are on disk"
    );
    assert_eq!(
        batch_written, batch_files,
        "the batch tree wrote {batch_written} files but only {batch_files} are on disk"
    );

    // Built before `root` is borrowed below, so the trees are removed on drop.
    let _guard = Tree(root.clone());
    let main = main_root.to_string_lossy().to_string();
    let batch = batch_root.to_string_lossy().to_string();

    eprintln!("--- batch check (each case run twice, warm result reported) ---");
    let off = run_case("fuzzy off", &main, &batch, false);
    let on = run_case("fuzzy on", &main, &batch, true);

    eprintln!(
        "--- summary: {main_files} main + {batch_files} batch files, warm: fuzzy-off {off_ms} ms, fuzzy-on {on_ms} ms, fuzzy cost {fuzzy_ms} ms",
        off_ms = off.total_ms,
        on_ms = on.total_ms,
        fuzzy_ms = on.total_ms.saturating_sub(off.total_ms),
    );
    eprintln!(
        "--- totals: {} batch files matched main, {} unparsed, across {} match + {} possible + {} new groups",
        on.batch_matched, on.unparsed, on.match_groups, on.possible_groups, on.not_in_main,
    );

    assert!(main_files > 0, "the main tree is empty; the fixture is wrong");
    assert!(batch_files > 0, "the batch tree is empty; the fixture is wrong");
    assert!(
        off.match_groups > 0,
        "the fixture produced no exact matches; the fixture is wrong"
    );
    assert!(
        on.possible_groups > 0,
        "the fixture produced no possible matches; the fixture is wrong"
    );
    assert!(
        on.not_in_main > 0,
        "the fixture produced no new names; the fixture is wrong"
    );

    // The important correctness check at scale: a batch name drawn from the
    // fresh pool shares no token with any main name, so no amount of fuzzy
    // matching may pair it with one. If this fails, the matcher is inventing
    // matches and a real user's results would be quietly wrong.
    let fresh_tokens: HashSet<String> = FRESH_FIRST_NAMES
        .iter()
        .chain(FRESH_LAST_NAMES.iter())
        .map(|name| name.to_lowercase())
        .collect();
    let bogus: Vec<&String> = on
        .possible_keys
        .iter()
        .filter(|key| key.split_whitespace().any(|t| fresh_tokens.contains(t)))
        .collect();
    assert!(
        bogus.is_empty(),
        "fuzzy matching paired {} group(s) built from names absent from main, e.g. {:?}",
        bogus.len(),
        &bogus[..bogus.len().min(5)]
    );
}
