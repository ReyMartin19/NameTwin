use std::collections::{BTreeMap, HashMap};

use strsim::osa_distance;

use crate::model::{FileEntry, Group, ScanResult};
use crate::normalize::{display_name_from_key, title_case};
use crate::scan::{ScanOutput, ScannedFile};

/// Minimum token length eligible for a fuzzy comparison. Shorter tokens must
/// match exactly.
const FUZZY_MIN_TOKEN_LEN: usize = 5;

/// Builds the full scan result from a completed walk.
pub fn build_result(out: ScanOutput, fuzzy: bool) -> ScanResult {
    let ScanOutput {
        files,
        unparsed,
        skipped_items,
    } = out;

    let total_files = files.len() + unparsed.len();

    // Exact groups: identical key, two or more files.
    let mut by_key: BTreeMap<String, Vec<ScannedFile>> = BTreeMap::new();
    for file in files {
        by_key.entry(file.key.clone()).or_default().push(file);
    }

    let mut exact_groups: Vec<Group> = Vec::new();
    // Keys holding exactly one file are the only ones eligible for fuzzy
    // matching, so keep their files aside as we consume the map.
    let mut singletons: BTreeMap<String, Vec<ScannedFile>> = BTreeMap::new();

    for (key, group_files) in by_key {
        if group_files.len() >= 2 {
            exact_groups.push(make_group(key, group_files));
        } else {
            singletons.insert(key, group_files);
        }
    }

    let possible_groups = if fuzzy {
        build_possible_groups(&singletons)
    } else {
        Vec::new()
    };

    let mut unparsed = unparsed;
    unparsed.sort_by(|a, b| a.path.cmp(&b.path));

    ScanResult {
        total_files,
        skipped_items,
        exact_groups,
        possible_groups,
        unparsed,
    }
}

/// Merges near-identical keys that each hold a single file, then keeps the
/// merged sets that reach two files or more.
fn build_possible_groups(singletons: &BTreeMap<String, Vec<ScannedFile>>) -> Vec<Group> {
    let keys: Vec<String> = singletons.keys().cloned().collect();
    let mut clusters = cluster_keys(&keys);

    clusters.retain(|cluster| {
        cluster
            .iter()
            .filter_map(|k| singletons.get(k))
            .map(|files| files.len())
            .sum::<usize>()
            >= 2
    });

    let mut groups: Vec<Group> = clusters
        .drain(..)
        .map(|cluster| {
            let merged: Vec<ScannedFile> = cluster
                .iter()
                .filter_map(|k| singletons.get(k))
                .flat_map(|files| files.iter().cloned())
                .collect();
            make_group(representative_key(&cluster), merged)
        })
        .collect();

    groups.sort_by(|a, b| {
        a.display_name
            .to_lowercase()
            .cmp(&b.display_name.to_lowercase())
    });
    groups
}

/// Groups near-identical keys into clusters without chaining.
///
/// Keys are visited in sorted order. A key joins the first cluster whose seed
/// (its first, lexicographically smallest key) it matches, otherwise it seeds a
/// new cluster. Comparing only against the seed keeps clustering
/// non-transitive: `martin` / `martine` / `martinn` produce one pair and one
/// singleton rather than a single drifting cluster.
///
/// This is the indexed form of [`cluster_keys_reference`]. The index narrows
/// the candidate set to seeds that could possibly match; every candidate is
/// still verified with [`keys_fuzzy_match`], so the index can only ever skip
/// seeds that were never going to match. The result is identical to the
/// reference, including which cluster wins when a key matches several seeds.
fn cluster_keys(keys: &[String]) -> Vec<Vec<String>> {
    let mut sorted = keys.to_vec();
    sorted.sort();
    sorted.dedup();

    let mut index = SeedIndex::default();
    let mut marks = Marks::default();
    let mut clusters: Vec<Vec<String>> = Vec::new();

    for key in sorted {
        // `candidates` is ascending, so the first seed that verifies is the
        // same cluster the linear scan would have picked.
        let matched = index
            .candidates(&key, &mut marks)
            .into_iter()
            .find(|&id| keys_fuzzy_match(&index.seeds[id], &key));

        match matched {
            Some(id) => clusters[id].push(key),
            None => {
                // A seed is only ever added when it opens a new cluster, so a
                // seed's id is always its own cluster's index.
                index.insert(&key);
                clusters.push(vec![key]);
            }
        }
    }

    clusters
}

/// The original linear-scan implementation, kept as a test oracle.
#[cfg(test)]
fn cluster_keys_reference(keys: &[String]) -> Vec<Vec<String>> {
    let mut sorted = keys.to_vec();
    sorted.sort();
    sorted.dedup();

    let mut clusters: Vec<Vec<String>> = Vec::new();

    for key in sorted {
        match clusters
            .iter_mut()
            .find(|cluster| keys_fuzzy_match(&cluster[0], &key))
        {
            Some(cluster) => cluster.push(key),
            None => clusters.push(vec![key]),
        }
    }

    clusters
}

/// 64-bit FNV-1a. The index stores these instead of the token strings to keep
/// memory down; a collision only adds a candidate, which is then verified, so
/// the hash can never cause a match to be missed.
fn hash_token(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x100_0000_01b3;

    let mut hash = OFFSET;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// Every hash a token must be reachable by: the token itself, plus the token
/// with each single character deleted.
///
/// Two tokens within optimal string alignment distance 1 always share one of
/// these, for all four single-edit operations:
/// substitution and deletion share the shorter form, insertion shares the
/// longer token verbatim, and an adjacent transposition shares the form with
/// the moved character removed from both sides.
///
/// The deletion variant is only generated for tokens long enough for
/// [`tokens_match`] to compare them at all, which is what keeps the candidate
/// set small. The length check is in bytes, matching `tokens_match`.
fn token_neighborhood_hashes(token: &str) -> Vec<u64> {
    let mut hashes = Vec::with_capacity(token.len() + 1);
    hashes.push(hash_token(token.as_bytes()));

    if token.len() >= FUZZY_MIN_TOKEN_LEN {
        let mut shortened = String::with_capacity(token.len());
        for (index, ch) in token.char_indices() {
            shortened.clear();
            shortened.push_str(&token[..index]);
            shortened.push_str(&token[index + ch.len_utf8()..]);
            hashes.push(hash_token(shortened.as_bytes()));
        }
    }

    hashes
}

/// Seeds holding a near token at one aligned position.
#[derive(Default, Clone)]
struct PositionIndex {
    buckets: HashMap<u64, Vec<usize>>,
}

/// Searchable set of cluster seed keys, bucketed by token count and then by
/// aligned position.
#[derive(Default)]
struct SeedIndex {
    /// Seed id to its key, so candidates can be verified.
    seeds: Vec<String>,
    /// Only seeds with the same token count as a query can match it.
    by_token_count: HashMap<usize, Vec<PositionIndex>>,
}

impl SeedIndex {
    fn insert(&mut self, key: &str) {
        let tokens: Vec<&str> = key.split_whitespace().collect();
        if tokens.is_empty() {
            return;
        }

        let id = self.seeds.len();
        let positions = self
            .by_token_count
            .entry(tokens.len())
            .or_insert_with(|| vec![PositionIndex::default(); tokens.len()]);

        for (index, token) in tokens.iter().enumerate() {
            for hash in token_neighborhood_hashes(token) {
                positions[index].buckets.entry(hash).or_default().push(id);
            }
        }

        self.seeds.push(key.to_string());
    }

    /// Ids of the seeds that could possibly match `key`, ascending.
    ///
    /// A seed is only a candidate when every aligned position holds a token
    /// within range, so the per-position posting lists are intersected. Rather
    /// than building and sorting a list per position, each position just votes
    /// for the seeds in its union and a counter keeps the ones that were voted
    /// for everywhere. That keeps the cost at one pass over the posting lists,
    /// which matters because a short shared token such as a first name can
    /// appear in hundreds of seeds. The resulting set is still a superset of
    /// the true matches: the predicate itself decides.
    fn candidates(&self, key: &str, marks: &mut Marks) -> Vec<usize> {
        let tokens: Vec<&str> = key.split_whitespace().collect();
        let Some(positions) = self.by_token_count.get(&tokens.len()) else {
            return Vec::new();
        };

        let needed = tokens.len();
        let mut hits: Vec<usize> = Vec::new();
        marks.begin_query();

        for (index, token) in tokens.iter().enumerate() {
            marks.begin_position();
            for hash in token_neighborhood_hashes(token) {
                let Some(bucket) = positions[index].buckets.get(&hash) else {
                    continue;
                };
                for &id in bucket {
                    if marks.is_marked(id) {
                        continue;
                    }
                    marks.mark(id);
                    if marks.vote(id) == needed {
                        hits.push(id);
                    }
                }
            }
        }

        // Buckets are visited in hash order, so restore seed order. Only the
        // genuinely close seeds land here, so this stays small. Ascending is
        // what preserves "first matching cluster wins".
        hits.sort_unstable();
        hits
    }
}

/// Reusable scratch space for intersecting posting lists without allocating or
/// sorting anything per query.
#[derive(Default)]
struct Marks {
    /// Bumped once per query; owns the per-query position counts.
    generation: u32,
    /// Bumped once per position; stops one seed being counted twice at the
    /// same position via two different neighbourhood hashes.
    position: u32,
    /// Which generation each id's count belongs to.
    counted: Vec<u32>,
    /// How many positions each id has satisfied this query.
    counts: Vec<u16>,
    /// Which position generation each id was last seen in.
    marked: Vec<u32>,
}

impl Marks {
    fn begin_query(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            // Wrapped around: clear so a stale count cannot read as current.
            self.counted.clear();
            self.counts.clear();
            self.generation = 1;
        }
    }

    fn begin_position(&mut self) {
        self.position = self.position.wrapping_add(1);
        if self.position == 0 {
            self.marked.clear();
            self.position = 1;
        }
    }

    fn is_marked(&self, id: usize) -> bool {
        self.marked.get(id) == Some(&self.position)
    }

    fn mark(&mut self, id: usize) {
        if self.marked.len() <= id {
            self.marked.resize(id + 1, 0);
        }
        self.marked[id] = self.position;
    }

    /// Record that `id` satisfied one more position, returning the running
    /// total.
    fn vote(&mut self, id: usize) -> usize {
        if self.counted.len() <= id {
            self.counted.resize(id + 1, 0);
            self.counts.resize(id + 1, 0);
        }
        self.counts[id] = if self.counted[id] == self.generation {
            self.counts[id] + 1
        } else {
            self.counted[id] = self.generation;
            1
        };
        self.counts[id] as usize
    }
}

/// True when two keys have the same token count and every aligned token is
/// either identical or within Damerau-Levenshtein distance 1 (tokens of 5+
/// characters only; shorter tokens must match exactly).
fn keys_fuzzy_match(a: &str, b: &str) -> bool {
    let a_tokens: Vec<&str> = a.split_whitespace().collect();
    let b_tokens: Vec<&str> = b.split_whitespace().collect();

    if a_tokens.len() != b_tokens.len() || a_tokens.is_empty() {
        return false;
    }

    a_tokens
        .iter()
        .zip(b_tokens.iter())
        .all(|(x, y)| tokens_match(x, y))
}

fn tokens_match(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    // Short tokens must match exactly.
    if a.len() < FUZZY_MIN_TOKEN_LEN || b.len() < FUZZY_MIN_TOKEN_LEN {
        return false;
    }
    osa_distance(a, b) <= 1
}

/// Total edit distance between two keys, or `None` when they are not a
/// candidate pair at all.
///
/// This is the same comparability rule as [`keys_fuzzy_match`], but it also
/// reports *how far apart* the keys are, so the batch check can prefer the
/// closest main key. Identical tokens cost nothing, including short ones; a
/// short token that differs makes the pair incomparable rather than distant,
/// because the predicate would reject it outright.
pub(crate) fn key_distance(a: &str, b: &str) -> Option<usize> {
    let a_tokens: Vec<&str> = a.split_whitespace().collect();
    let b_tokens: Vec<&str> = b.split_whitespace().collect();

    if a_tokens.len() != b_tokens.len() || a_tokens.is_empty() {
        return None;
    }

    let mut total = 0;
    for (x, y) in a_tokens.iter().zip(b_tokens.iter()) {
        if x == y {
            continue;
        }
        if x.len() < FUZZY_MIN_TOKEN_LEN || y.len() < FUZZY_MIN_TOKEN_LEN {
            return None;
        }
        let distance = osa_distance(x, y);
        if distance > 1 {
            return None;
        }
        total += distance;
    }

    Some(total)
}

/// For every query key, the single best seed key under the fuzzy predicate.
///
/// Unlike [`cluster_keys`], which keeps one seed per cluster, this asks "which
/// of these seeds is closest?" and answers with at most one match per query. The
/// winner is the smallest total edit distance, and ties go to the
/// lexicographically smallest seed, so the result never depends on iteration
/// order. Queries with no qualifying seed are absent from the map.
///
/// Seeds are all of `seed_keys` (not just cluster openings), and every
/// candidate the index returns is still verified with the predicate, so the
/// index can only skip seeds that were never going to qualify.
pub(crate) fn best_fuzzy_seed_per_key(
    seed_keys: &[String],
    queries: &[String],
) -> BTreeMap<String, String> {
    let mut sorted_seeds = seed_keys.to_vec();
    sorted_seeds.sort();
    sorted_seeds.dedup();

    let mut index = SeedIndex::default();
    for seed in &sorted_seeds {
        index.insert(seed);
    }

    let mut sorted_queries = queries.to_vec();
    sorted_queries.sort();
    sorted_queries.dedup();

    let mut marks = Marks::default();
    let mut best: BTreeMap<String, String> = BTreeMap::new();

    for query in sorted_queries {
        let mut winner: Option<(usize, String)> = None;

        for id in index.candidates(&query, &mut marks) {
            let seed = &index.seeds[id];
            if !keys_fuzzy_match(seed, &query) {
                continue;
            }
            // Verified above, so this always yields a distance.
            let distance = key_distance(seed, &query).unwrap_or(usize::MAX);
            match &winner {
                Some((best_distance, best_seed))
                    if (*best_distance, best_seed.as_str()) <= (distance, seed.as_str()) => {}
                _ => winner = Some((distance, seed.clone())),
            }
        }

        if let Some((_, seed)) = winner {
            best.insert(query, seed);
        }
    }

    best
}

/// The shortest key in a cluster names the group, so the label is stable.
fn representative_key(cluster: &[String]) -> String {
    cluster
        .iter()
        .min_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)))
        .cloned()
        .unwrap_or_default()
}

/// Assembles a group: sorts files newest-first, marks the newest, and derives
/// the display name from the most common original-name token set.
fn make_group(key: String, files: Vec<ScannedFile>) -> Group {
    let mut entries: Vec<FileEntry> = files.iter().map(|f| f.entry.clone()).collect();

    // Newest first; ties broken by larger size, then by path for determinism.
    entries.sort_by(|a, b| {
        b.modified_iso
            .cmp(&a.modified_iso)
            .then_with(|| b.size_bytes.cmp(&a.size_bytes))
            .then_with(|| a.path.cmp(&b.path))
    });

    for (index, entry) in entries.iter_mut().enumerate() {
        entry.is_newest = index == 0;
    }

    let low_confidence = key.split_whitespace().count() < 2;
    let display_name = derive_display_name(&files, &key);

    Group {
        display_name,
        key,
        low_confidence,
        files: entries,
    }
}

/// Picks the most common title-cased original-name rendering in the group.
///
/// Each file's own stem is normalised to title case; whichever rendering the
/// most files agree on wins, with alphabetical order breaking ties. Falls back
/// to the title-cased key when no rendering survives cleaning.
///
/// Shared with the batch check, so a name is labelled the same way in both
/// modes.
pub(crate) fn derive_display_name(files: &[ScannedFile], key: &str) -> String {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for file in files {
        let stem = crate::model::stem_of(&file.entry.name);
        let candidate = title_case(&crate::normalize::strip_diacritics(stem));
        let candidate = candidate.trim().to_string();
        if !candidate.is_empty() {
            *counts.entry(candidate).or_default() += 1;
        }
    }

    counts
        .into_iter()
        .max_by(|(a_name, a_count), (b_name, b_count)| {
            a_count.cmp(b_count).then_with(|| b_name.cmp(a_name))
        })
        .map(|(name, _)| name)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| display_name_from_key(key))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::model::{FileKind, UnparsedFile};
    use crate::scan::CancelToken;

    fn file(name: &str, folder: &str, modified: &str, size: u64) -> ScannedFile {
        let key = crate::normalize::name_key(
            crate::model::stem_of(name),
            &crate::normalize::NoiseWords::defaults(),
        );
        ScannedFile {
            entry: FileEntry {
                name: name.to_string(),
                path: format!("{folder}\\{name}"),
                folder: folder.to_string(),
                ext: crate::model::extension_of(name).unwrap_or_default().to_lowercase(),
                kind: FileKind::Excel,
                modified_iso: modified.to_string(),
                size_bytes: size,
                is_newest: false,
                source: None,
            },
            key,
        }
    }

    #[test]
    fn groups_two_files_from_different_folders() {
        let out = ScanOutput {
            files: vec![
                file("Rey, Martin.xlsx", "C:\\a", "2024-01-01T00:00:00Z", 100),
                file("Martin Rey.docx", "C:\\b", "2024-02-01T00:00:00Z", 200),
            ],
            unparsed: vec![],
            skipped_items: 0,
        };

        let result = build_result(out, false);

        assert_eq!(result.total_files, 2);
        assert_eq!(result.exact_groups.len(), 1);
        let group = &result.exact_groups[0];
        assert_eq!(group.key, "martin rey");
        assert!(!group.low_confidence);
        assert_eq!(group.files.len(), 2);
        // Newest file is the Feb one, listed first.
        assert_eq!(group.files[0].name, "Martin Rey.docx");
        assert!(group.files[0].is_newest);
        assert!(!group.files[1].is_newest);
    }

    #[test]
    fn single_files_are_not_groups() {
        let out = ScanOutput {
            files: vec![file("Solo Person.xlsx", "C:\\a", "2024-01-01T00:00:00Z", 100)],
            unparsed: vec![],
            skipped_items: 0,
        };

        let result = build_result(out, false);
        assert!(result.exact_groups.is_empty());
    }

    #[test]
    fn single_token_group_is_low_confidence() {
        let out = ScanOutput {
            files: vec![
                file("Madonna.xlsx", "C:\\a", "2024-01-01T00:00:00Z", 100),
                file("Madonna.docx", "C:\\b", "2024-01-02T00:00:00Z", 100),
            ],
            unparsed: vec![],
            skipped_items: 0,
        };

        let result = build_result(out, false);
        assert_eq!(result.exact_groups.len(), 1);
        assert!(result.exact_groups[0].low_confidence);
    }

    #[test]
    fn newest_breaks_ties_on_larger_size() {
        let out = ScanOutput {
            files: vec![
                file("Rey, Martin.xlsx", "C:\\a", "2024-01-01T00:00:00Z", 10),
                file("Martin Rey.docx", "C:\\b", "2024-01-01T00:00:00Z", 900),
            ],
            unparsed: vec![],
            skipped_items: 0,
        };

        let result = build_result(out, false);
        let group = &result.exact_groups[0];
        assert_eq!(group.key, "martin rey");
        assert_eq!(group.files[0].name, "Martin Rey.docx");
        assert!(group.files[0].is_newest);
        assert_eq!(group.files[1].name, "Rey, Martin.xlsx");
        assert!(!group.files[1].is_newest);
    }

    #[test]
    fn fuzzy_is_off_by_default_and_never_mixes_into_exact() {
        let make = || ScanOutput {
            files: vec![
                file("Rey, Martin.xlsx", "C:\\a", "2024-01-01T00:00:00Z", 100),
                file("Martin Rey.docx", "C:\\b", "2024-01-02T00:00:00Z", 100),
                file("Martine Rey.xls", "C:\\c", "2024-01-03T00:00:00Z", 100),
            ],
            unparsed: vec![],
            skipped_items: 0,
        };

        let result = build_result(make(), false);
        assert_eq!(result.exact_groups.len(), 1);
        assert!(result.possible_groups.is_empty());

        let result = build_result(make(), true);
        // The two "martin rey" files stay together; the near-name singleton is
        // reported separately and never folded into the exact group.
        assert_eq!(result.exact_groups.len(), 1);
        assert_eq!(result.exact_groups[0].files.len(), 2);
        assert!(result.possible_groups.is_empty());
    }

    #[test]
    fn fuzzy_merges_near_names() {
        // "martin" and "martine" differ by one edit and both clear 5
        // characters; "rey" is identical on both sides.
        let out = ScanOutput {
            files: vec![
                file("Rey, Martin.xlsx", "C:\\a", "2024-01-01T00:00:00Z", 100),
                file("Rey, Martine.docx", "C:\\b", "2024-01-02T00:00:00Z", 100),
            ],
            unparsed: vec![],
            skipped_items: 0,
        };

        let result = build_result(out, true);
        assert!(result.exact_groups.is_empty());
        assert_eq!(result.possible_groups.len(), 1);
        assert_eq!(result.possible_groups[0].files.len(), 2);
    }

    #[test]
    fn fuzzy_clustering_is_not_transitive() {
        // Each neighbouring pair is one insertion apart, but the outer pair is
        // two insertions apart. Clustering must not chain them into one group.
        let a = "rey martin".to_string();
        let b = "rey martinn".to_string();
        let c = "rey martinnn".to_string();

        assert!(keys_fuzzy_match(&a, &b), "martin vs martinn should match");
        assert!(keys_fuzzy_match(&b, &c), "martinn vs martinnn should match");
        assert!(
            !keys_fuzzy_match(&a, &c),
            "martin vs martinnn must not match"
        );

        let clusters = cluster_keys(&[a.clone(), b.clone(), c.clone()]);

        // Sorted order puts "rey martin" first, so it seeds the first cluster
        // and absorbs "rey martinn"; "rey martinnn" cannot join it.
        assert_eq!(clusters.len(), 2, "clusters were {clusters:?}");
        assert_eq!(clusters[0], vec![a, b]);
        assert_eq!(clusters[1], vec![c]);
    }

    #[test]
    fn non_transitive_clustering_still_pairs_neighbours() {
        let a = "rey martin".to_string();
        let b = "rey martine".to_string();
        assert_eq!(cluster_keys(&[b.clone(), a.clone()]), vec![vec![a, b]]);
    }

    #[test]
    fn fuzzy_does_not_duplicate_files_already_in_exact_groups() {
        // "martina rey" appears twice (exact) while "martina reyes" is a
        // singleton; the singleton must not be pulled into the exact group.
        let out = ScanOutput {
            files: vec![
                file("Rey, Martina.xlsx", "C:\\a", "2024-01-01T00:00:00Z", 100),
                file("Martina Rey.docx", "C:\\b", "2024-01-02T00:00:00Z", 100),
                file("Martina Reyes.xls", "C:\\c", "2024-01-03T00:00:00Z", 100),
            ],
            unparsed: vec![],
            skipped_items: 0,
        };

        let result = build_result(out, true);
        assert_eq!(result.exact_groups.len(), 1);
        assert_eq!(result.exact_groups[0].files.len(), 2);
        // The lone singleton cannot pair up, so no possible group forms.
        assert!(result.possible_groups.is_empty());
    }

    #[test]
    fn fuzzy_requires_identical_token_count() {
        assert!(!keys_fuzzy_match("rey martin", "rey martin junior"));
        assert!(keys_fuzzy_match("rey martin", "rey martina"));
    }

    #[test]
    fn fuzzy_requires_exact_match_for_short_tokens() {
        // "rey" is shorter than 5 characters, so it must be identical.
        assert!(!keys_fuzzy_match("rey martin", "reh martin"));
        // The long token still matches, so this pair as a whole does match.
        assert!(keys_fuzzy_match("rey martin", "rey martina"));
        // ...but a differing short token blocks the match.
        assert!(!keys_fuzzy_match("rey martin", "rey martha"));
    }

    #[test]
    fn fuzzy_needs_five_characters_before_it_will_compare() {
        // "ann" vs "ana" is one edit, but both are under 5 characters.
        assert!(!keys_fuzzy_match("ann roth", "ana roth"));
        // "roth" vs "rods" is one edit, but both are under 5 characters.
        assert!(!keys_fuzzy_match("ann roth", "ann rods"));
        // "martin" vs "martine" is one edit and both clear 5 characters.
        assert!(keys_fuzzy_match("rey martin", "rey martine"));
    }

    #[test]
    fn fuzzy_does_not_match_distant_names() {
        assert!(!keys_fuzzy_match("martin rey", "sandra lopez"));
        assert!(!keys_fuzzy_match("alexandra smith", "alexander smyth"));
    }

    #[test]
    fn adjacent_transposition_still_pairs_through_the_index() {
        // A transposition moves one character position, so the two spellings
        // only share a neighbourhood hash if that character is deleted from
        // both sides. This is the case a naive single-deletion index misses.
        assert!(keys_fuzzy_match("rey martin", "rey mratin"));
        assert_eq!(
            cluster_keys(&["rey mratin".to_string(), "rey martin".to_string()]),
            vec![vec!["rey martin".to_string(), "rey mratin".to_string()]]
        );
    }

    #[test]
    fn token_neighborhood_covers_every_distance_one_pair() {
        // Exhaustive over a two-letter alphabet at the lengths the predicate
        // actually compares. Any distance-1 pair that failed to share a
        // neighbourhood hash would let the index skip a real match.
        let mut words: Vec<String> = Vec::new();
        for len in [5usize, 6, 7] {
            for bits in 0..(1usize << len) {
                words.push(
                    (0..len)
                        .map(|i| if bits & (1 << i) == 0 { 'a' } else { 'b' })
                        .collect(),
                );
            }
        }

        for a in &words {
            // The identity hash plus one per character: the index must stay a
            // narrow window, not a full table. Counted before any de-dup, since
            // repetitive words such as "aaaaa" collapse to the same deletion.
            assert_eq!(token_neighborhood_hashes(a).len(), a.len() + 1);

            let neighborhood: HashSet<u64> = token_neighborhood_hashes(a).into_iter().collect();
            for b in &words {
                if a == b || osa_distance(a, b) > 1 {
                    continue;
                }
                assert!(
                    token_neighborhood_hashes(b)
                        .iter()
                        .any(|hash| neighborhood.contains(hash)),
                    "{a} and {b} are within distance 1 but share no neighbourhood hash"
                );
            }
        }
    }

    #[test]
    fn short_tokens_get_an_exact_only_neighborhood() {
        // Under the minimum length the predicate demands an exact match, so
        // widening the window would only add wasted probes.
        assert_eq!(token_neighborhood_hashes("roth"), vec![hash_token(b"roth")]);
        assert_eq!(token_neighborhood_hashes("ana"), vec![hash_token(b"ana")]);
    }

    #[test]
    fn indexed_clustering_matches_the_reference_on_a_small_universe() {
        // Exhaustive over a token pool that mixes under- and over-length tokens
        // with a typo already present, so pairs exist that share a neighbour
        // and therefore compete to seed the same key.
        let pool = ["rey", "ana", "martin", "mratin", "lopez", "sandrs"];

        let mut keys: Vec<String> = Vec::new();
        for token in pool {
            keys.push(token.to_string());
            for other in pool {
                keys.push(format!("{token} {other}"));
            }
        }

        assert_eq!(cluster_keys(&keys), cluster_keys_reference(&keys));
    }

    #[test]
    fn indexed_clustering_matches_the_reference_on_generated_names() {
        for seed in [1u64, 7, 42, 1234, 98765, 0xDEAD_BEEF] {
            for count in [1usize, 2, 5, 50, 400] {
                let keys = generated_keys(seed, count);
                assert_eq!(
                    cluster_keys(&keys),
                    cluster_keys_reference(&keys),
                    "indexed clustering diverged for seed {seed} at {count} keys"
                );
            }
        }

        // One larger set, where seed selection really starts to matter.
        let keys = generated_keys(42, 2500);
        assert_eq!(
            cluster_keys(&keys),
            cluster_keys_reference(&keys),
            "indexed clustering diverged on the large generated set"
        );
    }

    #[test]
    fn indexed_clustering_only_verifies_a_few_seeds() {
        // The old scan ran the predicate against every existing seed for every
        // key, which is quadratic. Counting predicate calls is the metric that
        // tracks cost: a posting entry the index walks over is a compare and an
        // increment, while a predicate call is a Damerau-Levenshtein pass.
        let distinct: Vec<String> = (0..4000).map(Rng::unique_name).collect();
        let (seeds, checks) = count_verifications(&distinct);
        assert_eq!(seeds, 4000, "fixture should be all singletons");
        let quadratic = 4000 * 3999 / 2;
        assert!(
            checks < quadratic / 100,
            "ran the predicate {checks} times against a possible {quadratic}"
        );

        // Near-duplicates force real comparisons, so a regression that widened
        // the candidate set would show up here even though the first set can be
        // answered without verifying anything.
        let clustered: Vec<String> = (0..1500)
            .map(|i| {
                let name = Rng::unique_name(i);
                match i % 3 {
                    0 => name,
                    1 => inject_typo(&name, i as u64),
                    _ => inject_typo(&inject_typo(&name, i as u64), i as u64 / 7),
                }
            })
            .collect();
        let (_, checks) = count_verifications(&clustered);
        let quadratic = 1500 * 1499 / 2;
        assert!(checks > 0, "fixture should force some comparisons");
        assert!(
            checks < quadratic / 100,
            "ran the predicate {checks} times against a possible {quadratic}"
        );
    }

    /// Mirrors the loop in `cluster_keys`, reporting how many seeds were opened
    /// and how often the predicate ran.
    fn count_verifications(keys: &[String]) -> (usize, usize) {
        let mut sorted = keys.to_vec();
        sorted.sort();
        sorted.dedup();

        let mut index = SeedIndex::default();
        let mut marks = Marks::default();
        let mut checks = 0;

        for key in sorted {
            let mut matched = None;
            for id in index.candidates(&key, &mut marks) {
                checks += 1;
                if keys_fuzzy_match(&index.seeds[id], &key) {
                    matched = Some(id);
                    break;
                }
            }
            if matched.is_none() {
                index.insert(&key);
            }
        }

        (index.seeds.len(), checks)
    }

    /// Deterministic xorshift so the generated fixtures cannot drift.
    struct Rng {
        state: u64,
    }

    impl Rng {
        fn new(seed: u64) -> Self {
            Rng { state: seed | 1 }
        }

        fn next_u64(&mut self) -> u64 {
            let mut x = self.state;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.state = x;
            x
        }

        fn below(&mut self, bound: usize) -> usize {
            (self.next_u64() % bound as u64) as usize
        }

        /// A name guaranteed to sit at edit distance 2 or more from every other
        /// one this generator makes.
        ///
        /// Each base-3 digit is written twice and then followed by a separator
        /// letter. Names differing in one digit therefore differ in two
        /// positions, so a single substitution cannot bridge them, and no
        /// adjacent transposition helps either: within a doubled pair both
        /// characters are equal, and swapping a digit with the separator would
        /// put the separator where no name has one. Without the doubling,
        /// "user000123" and "user000124" are one edit apart and legitimately
        /// cluster.
        fn unique_name(index: usize) -> String {
            let mut rest = index;
            let mut body = String::new();
            for _ in 0..9 {
                let digit = b"012"[rest % 3] as char;
                rest /= 3;
                body.push(digit);
                body.push(digit);
                body.push('z');
            }
            format!("user{body} name")
        }
    }

    /// Name sets built from a mixed pool, with typos, repeated tokens and
    /// short tokens, which is where seed selection and neighborhood width are
    /// most likely to diverge.
    fn generated_keys(seed: u64, count: usize) -> Vec<String> {
        const SHORT: [&str; 6] = ["rey", "ann", "bob", "ana", "lee", "kim"];
        const LONG: [&str; 6] = [
            "martin",
            "sandra",
            "lopez",
            "smith",
            "jonathan",
            "christopher",
        ];

        let mut rng = Rng::new(seed);
        let mut keys: Vec<String> = Vec::with_capacity(count);

        for _ in 0..count {
            let token_count = 1 + rng.below(4);
            let mut parts: Vec<String> = Vec::with_capacity(token_count);

            for _ in 0..token_count {
                let pool = if rng.next_u64() % 2 == 0 { &SHORT[..] } else { &LONG[..] };
                let mut token = pool[rng.below(pool.len())].to_string();

                // Repeat an earlier token, giving keys like "rey rey".
                if rng.below(8) == 0 && !parts.is_empty() {
                    token = parts[rng.below(parts.len())].clone();
                }

                token = inject_typo(&token, rng.next_u64());
                parts.push(token);
            }

            keys.push(parts.join(" "));
        }

        keys
    }

    /// Apply one of the four single-edit operations, or none.
    fn inject_typo(token: &str, kind: u64) -> String {
        let mut chars: Vec<char> = token.chars().collect();

        match kind % 5 {
            0 if chars.len() > 1 => {
                let index = (chars.len() - 1) / 2;
                chars[index] = if chars[index] == 'e' { 'a' } else { 'e' };
            }
            1 if chars.len() > 1 => {
                let index = (kind as usize / 5) % (chars.len() - 1);
                chars.swap(index, index + 1);
            }
            2 => {
                let index = (kind as usize / 5) % chars.len().max(1);
                chars.insert(index.min(chars.len()), 'q');
            }
            3 if chars.len() > 1 => {
                let index = (kind as usize / 5) % chars.len();
                chars.remove(index);
            }
            _ => return token.to_string(),
        }

        chars.into_iter().collect()
    }

    #[test]
    fn display_name_prefers_the_most_common_original_rendering() {
        let out = ScanOutput {
            files: vec![
                file("Rey, Martin.xlsx", "C:\\a", "2024-01-01T00:00:00Z", 100),
                file("REY MARTIN.docx", "C:\\b", "2024-01-02T00:00:00Z", 100),
                file("martin rey.xls", "C:\\c", "2024-01-03T00:00:00Z", 100),
            ],
            unparsed: vec![],
            skipped_items: 0,
        };

        let result = build_result(out, false);
        let group = &result.exact_groups[0];
        // All three title-case to the same rendering.
        assert_eq!(group.display_name, "Martin Rey");
    }

    #[test]
    fn unparsed_files_are_reported_and_sorted() {
        let out = ScanOutput {
            files: vec![],
            unparsed: vec![
                UnparsedFile {
                    name: "zzz Service Record 2020.xlsx".into(),
                    path: "C:\\z.xlsx".into(),
                    folder: "C:\\".into(),
                    ext: "xlsx".into(),
                    kind: FileKind::Excel,
                    modified_iso: "2024-01-01T00:00:00Z".into(),
                    size_bytes: 1,
                },
                UnparsedFile {
                    name: "aaa Service Record 2020.xlsx".into(),
                    path: "C:\\a.xlsx".into(),
                    folder: "C:\\".into(),
                    ext: "xlsx".into(),
                    kind: FileKind::Excel,
                    modified_iso: "2024-01-01T00:00:00Z".into(),
                    size_bytes: 1,
                },
            ],
            skipped_items: 3,
        };

        let result = build_result(out, false);
        assert_eq!(result.unparsed.len(), 2);
        assert_eq!(result.unparsed[0].path, "C:\\a.xlsx");
        assert_eq!(result.total_files, 2);
        assert_eq!(result.skipped_items, 3);
    }

    #[test]
    fn cancel_token_round_trips() {
        let token = CancelToken::new();
        assert!(!token.is_cancelled());
        token.cancel();
        assert!(token.is_cancelled());
        token.reset();
        assert!(!token.is_cancelled());
    }
}
