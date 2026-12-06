//! Pure rename rules and preview planning.
//!
//! This module never touches the filesystem. It can transform names and
//! determine which destinations are safe before a later stage applies them.

use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};

const DEFAULT_RENAME_WORDS: &[&str] = &[
    "service", "record", "records", "sr", "copy", "final", "scanned", "scan", "scans", "updated",
    "latest", "new", "old", "file", "form", "employee", "emp",
];

const DEFAULT_PARTICLES: &[&str] = &[
    "al", "ap", "da", "de", "de la", "del", "di", "du", "el", "la", "le", "van", "von",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CaseMode {
    TitleCase,
    Uppercase,
    Lowercase,
    SentenceCase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextPosition {
    Start,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NameOrderDirection {
    LastFirstToFirstLast,
    FirstLastToLastFirst,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "options", rename_all = "camelCase")]
pub enum RenameOperation {
    ChangeCase {
        mode: CaseMode,
    },
    AddText {
        text: String,
        position: TextPosition,
        separator: String,
    },
    FindReplace {
        find: String,
        replacement: String,
        match_case: bool,
        whole_word: bool,
    },
    RemoveJunk {
        remove_copy_markers: bool,
        words: Vec<String>,
    },
    Tidy {
        trim_ends: bool,
        collapse_spaces: bool,
        underscores_to_spaces: bool,
        comma_spacing: bool,
        remove_trailing_dot_or_space: bool,
    },
    NameOrder {
        direction: NameOrderDirection,
    },
    LowercaseExtension,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameRule {
    pub enabled: bool,
    pub operation: RenameOperation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameRules {
    #[serde(default = "default_rule_list")]
    pub rules: Vec<RenameRule>,
    #[serde(default)]
    pub keep_as_written: Vec<String>,
    #[serde(default)]
    pub lowercase_particles: bool,
    #[serde(default = "default_particles")]
    pub particles: Vec<String>,
}

fn default_particles() -> Vec<String> {
    DEFAULT_PARTICLES
        .iter()
        .map(|word| (*word).to_string())
        .collect()
}

fn default_rule_list() -> Vec<RenameRule> {
    vec![
        RenameRule {
            enabled: false,
            operation: RenameOperation::ChangeCase {
                mode: CaseMode::TitleCase,
            },
        },
        RenameRule {
            enabled: false,
            operation: RenameOperation::AddText {
                text: String::new(),
                position: TextPosition::Start,
                separator: " ".to_string(),
            },
        },
        RenameRule {
            enabled: false,
            operation: RenameOperation::FindReplace {
                find: String::new(),
                replacement: String::new(),
                match_case: false,
                whole_word: false,
            },
        },
        RenameRule {
            enabled: false,
            operation: RenameOperation::RemoveJunk {
                remove_copy_markers: true,
                words: DEFAULT_RENAME_WORDS
                    .iter()
                    .map(|word| (*word).to_string())
                    .collect(),
            },
        },
        RenameRule {
            enabled: false,
            operation: RenameOperation::Tidy {
                trim_ends: false,
                collapse_spaces: false,
                underscores_to_spaces: false,
                comma_spacing: false,
                remove_trailing_dot_or_space: false,
            },
        },
        RenameRule {
            enabled: false,
            operation: RenameOperation::NameOrder {
                direction: NameOrderDirection::LastFirstToFirstLast,
            },
        },
        RenameRule {
            enabled: false,
            operation: RenameOperation::LowercaseExtension,
        },
    ]
}

impl Default for RenameRules {
    fn default() -> Self {
        Self {
            rules: default_rule_list(),
            keep_as_written: Vec::new(),
            lowercase_particles: false,
            particles: default_particles(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransformResult {
    pub file_name: String,
    pub low_confidence: bool,
}

/// Applies the enabled rules in their configured order to a file name.
/// Ordinary rules operate on the name without its final extension.
pub fn transform_name(file_name: &str, rules: &RenameRules) -> TransformResult {
    let (stem, extension) = split_extension(file_name);
    let mut name = stem.to_string();
    let mut extension = extension.to_string();
    let mut low_confidence = false;

    for rule in &rules.rules {
        if !rule.enabled {
            continue;
        }

        match &rule.operation {
            RenameOperation::ChangeCase { mode } => {
                name = change_case(
                    &name,
                    *mode,
                    &rules.keep_as_written,
                    rules.lowercase_particles,
                    &rules.particles,
                );
            }
            RenameOperation::AddText {
                text,
                position,
                separator,
            } if !text.is_empty() => {
                name = match position {
                    TextPosition::Start if name.is_empty() => text.clone(),
                    TextPosition::Start => format!("{text}{separator}{name}"),
                    TextPosition::End if name.is_empty() => text.clone(),
                    TextPosition::End => format!("{name}{separator}{text}"),
                };
            }
            RenameOperation::AddText { .. } => {}
            RenameOperation::FindReplace {
                find,
                replacement,
                match_case,
                whole_word,
            } if !find.is_empty() => {
                name = replace_text(&name, find, replacement, *match_case, *whole_word);
            }
            RenameOperation::FindReplace { .. } => {}
            RenameOperation::RemoveJunk {
                remove_copy_markers,
                words,
            } => {
                let original_name = name.clone();
                if *remove_copy_markers {
                    name = remove_copy_markers_from_name(&name);
                }
                for word in words.iter().filter(|word| !word.is_empty()) {
                    name = replace_text(&name, word, "", false, true);
                }
                if name != original_name {
                    name = tidy_removed_junk(&name);
                }
            }
            RenameOperation::Tidy {
                trim_ends,
                collapse_spaces,
                underscores_to_spaces,
                comma_spacing,
                remove_trailing_dot_or_space,
            } => {
                name = tidy_name(
                    &name,
                    *trim_ends,
                    *collapse_spaces,
                    *underscores_to_spaces,
                    *comma_spacing,
                    *remove_trailing_dot_or_space,
                );
            }
            RenameOperation::NameOrder { direction } => {
                let (reordered, uncertain) = reorder_name(&name, *direction);
                name = reordered;
                low_confidence |= uncertain;
            }
            RenameOperation::LowercaseExtension => {
                extension = extension.to_lowercase();
            }
        }
    }

    TransformResult {
        file_name: format!("{name}{extension}"),
        low_confidence,
    }
}

fn split_extension(file_name: &str) -> (&str, &str) {
    match file_name.rfind('.') {
        Some(index) if index > 0 && index + 1 < file_name.len() => {
            (&file_name[..index], &file_name[index..])
        }
        _ => (file_name, ""),
    }
}

fn change_case(
    input: &str,
    mode: CaseMode,
    keep_as_written: &[String],
    lowercase_particles: bool,
    particles: &[String],
) -> String {
    let ranges = word_ranges(input);
    let particle_words = if lowercase_particles && mode == CaseMode::TitleCase {
        lowercase_particle_indices(input, &ranges, particles)
    } else {
        vec![false; ranges.len()]
    };
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    let mut sentence_started = false;

    for (index, (start, end)) in ranges.iter().copied().enumerate() {
        output.push_str(&input[cursor..start]);
        let word = &input[start..end];
        let (word_core, trailing_dots) = split_trailing_dots(word);

        if let Some(kept) = keep_as_written
            .iter()
            .find(|kept| kept.to_lowercase() == word_core.to_lowercase())
        {
            output.push_str(kept);
            output.push_str(trailing_dots);
            if mode == CaseMode::SentenceCase && word.chars().any(char::is_alphabetic) {
                sentence_started = true;
            }
        } else if particle_words[index] {
            output.push_str(&word.to_lowercase());
            if mode == CaseMode::SentenceCase && word.chars().any(char::is_alphabetic) {
                sentence_started = true;
            }
        } else {
            match mode {
                CaseMode::TitleCase => output.push_str(&title_word(word)),
                CaseMode::Uppercase => output.push_str(&word.to_uppercase()),
                CaseMode::Lowercase => output.push_str(&word.to_lowercase()),
                CaseMode::SentenceCase => {
                    output.push_str(&sentence_case_word(word, &mut sentence_started))
                }
            }
        }
        cursor = end;
    }

    output.push_str(&input[cursor..]);
    output
}

fn word_ranges(input: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut start = None;
    for (index, character) in input.char_indices() {
        let is_separator =
            character.is_whitespace() || matches!(character, ',' | '-' | '\'' | '\u{2019}');
        if is_separator {
            if let Some(word_start) = start.take() {
                ranges.push((word_start, index));
            }
        } else if start.is_none() {
            start = Some(index);
        }
    }
    if let Some(word_start) = start {
        ranges.push((word_start, input.len()));
    }
    ranges
}

fn split_trailing_dots(word: &str) -> (&str, &str) {
    let core_end = word.trim_end_matches('.').len();
    word.split_at(core_end)
}

fn title_word(word: &str) -> String {
    let (core, dots) = split_trailing_dots(word);
    if is_roman_numeral(core) {
        return format!("{}{dots}", core.to_uppercase());
    }

    let mut output = String::with_capacity(word.len());
    let mut capitalized = false;
    for character in core.chars() {
        if character.is_alphabetic() {
            if capitalized {
                output.extend(character.to_lowercase());
            } else {
                output.extend(character.to_uppercase());
                capitalized = true;
            }
        } else {
            output.push(character);
        }
    }
    output.push_str(dots);
    output
}

fn sentence_case_word(word: &str, started: &mut bool) -> String {
    let mut output = String::with_capacity(word.len());
    for character in word.chars() {
        if character.is_alphabetic() {
            if *started {
                output.extend(character.to_lowercase());
            } else {
                output.extend(character.to_uppercase());
                *started = true;
            }
        } else {
            output.push(character);
        }
    }
    output
}

fn is_roman_numeral(word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    let mut value = 0u32;
    let mut previous = 0u32;
    for character in word.to_uppercase().chars().rev() {
        let current = match character {
            'I' => 1,
            'V' => 5,
            'X' => 10,
            'L' => 50,
            'C' => 100,
            'D' => 500,
            'M' => 1000,
            _ => return false,
        };
        if current < previous {
            value -= current;
        } else {
            value += current;
            previous = current;
        }
    }
    value > 0 && value <= 3999 && roman_numeral(value) == word.to_uppercase()
}

fn roman_numeral(mut value: u32) -> String {
    const VALUES: &[(u32, &str)] = &[
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut numeral = String::new();
    for &(amount, symbol) in VALUES {
        while value >= amount {
            numeral.push_str(symbol);
            value -= amount;
        }
    }
    numeral
}

fn lowercase_particle_indices(
    input: &str,
    ranges: &[(usize, usize)],
    particles: &[String],
) -> Vec<bool> {
    let mut result = vec![false; ranges.len()];
    let candidates: Vec<Vec<String>> = particles
        .iter()
        .map(|particle| particle.split_whitespace().map(str::to_lowercase).collect())
        .filter(|words: &Vec<String>| !words.is_empty())
        .collect();

    let mut covered = vec![false; ranges.len()];
    for start in 0..ranges.len() {
        if covered[start] {
            continue;
        }
        let matched = candidates
            .iter()
            .filter(|candidate| start + candidate.len() <= ranges.len())
            .filter(|candidate| {
                candidate.iter().enumerate().all(|(offset, expected)| {
                    let (word_start, word_end) = ranges[start + offset];
                    input[word_start..word_end].to_lowercase() == *expected
                })
            })
            .filter(|candidate| {
                (start..start + candidate.len().saturating_sub(1)).all(|index| {
                    input[ranges[index].1..ranges[index + 1].0]
                        .chars()
                        .all(char::is_whitespace)
                })
            })
            .max_by_key(|candidate| candidate.len())
            .map(Vec::len);
        if let Some(length) = matched {
            if start > 0 {
                result[start..start + length].fill(true);
            }
            covered[start..start + length].fill(true);
        }
    }
    result
}

fn replace_text(
    input: &str,
    find: &str,
    replacement: &str,
    match_case: bool,
    whole_word: bool,
) -> String {
    if find.is_empty() {
        return input.to_string();
    }
    let matches = find_ranges(input, find, match_case, whole_word);
    if matches.is_empty() {
        return input.to_string();
    }

    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    for (start, end) in matches {
        output.push_str(&input[cursor..start]);
        output.push_str(replacement);
        cursor = end;
    }
    output.push_str(&input[cursor..]);
    output
}

fn find_ranges(input: &str, find: &str, match_case: bool, whole_word: bool) -> Vec<(usize, usize)> {
    if match_case {
        return input
            .match_indices(find)
            .filter_map(|(start, matched)| {
                let end = start + matched.len();
                (!whole_word || is_whole_word_match(input, start, end)).then_some((start, end))
            })
            .collect();
    }

    let mut folded = String::new();
    let mut folded_chars = Vec::new();
    for (original_start, character) in input.char_indices() {
        let original_end = original_start + character.len_utf8();
        let folded_start = folded.len();
        folded.extend(character.to_lowercase());
        let folded_end = folded.len();
        folded_chars.push((folded_start, folded_end, original_start, original_end));
    }

    let needle = find.to_lowercase();
    let mut matches = Vec::new();
    let mut cursor = 0;
    while cursor <= folded.len() {
        let Some(relative) = folded[cursor..].find(&needle) else {
            break;
        };
        let folded_start = cursor + relative;
        let folded_end = folded_start + needle.len();
        let start = folded_chars
            .binary_search_by_key(&folded_start, |(start, _, _, _)| *start)
            .ok()
            .map(|index| folded_chars[index].2);
        let end = folded_chars
            .binary_search_by_key(&folded_end, |(_, end, _, _)| *end)
            .ok()
            .map(|index| folded_chars[index].3);
        if let (Some(start), Some(end)) = (start, end) {
            if !whole_word || is_whole_word_match(input, start, end) {
                matches.push((start, end));
                cursor = folded_end;
                continue;
            }
        }
        cursor = folded_start + folded[folded_start..].chars().next().unwrap().len_utf8();
    }
    matches
}

fn is_whole_word_match(input: &str, start: usize, end: usize) -> bool {
    let is_word = |character: char| character.is_alphanumeric() || character == '_';
    let before_is_word = input[..start].chars().next_back().is_some_and(is_word);
    let after_is_word = input[end..].chars().next().is_some_and(is_word);
    !before_is_word && !after_is_word
}

fn remove_copy_markers_from_name(input: &str) -> String {
    let mut output = replace_text(input, "copy of", "", false, true);
    output = replace_text(&output, "- copy", "", false, false);

    let mut ranges = Vec::new();
    let bytes = output.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'(' {
            let start = index;
            index += 1;
            while index < bytes.len() && bytes[index].is_ascii_digit() {
                index += 1;
            }
            if index > start + 1 && index < bytes.len() && bytes[index] == b')' {
                ranges.push((start, index + 1));
            }
        }
        index += 1;
    }
    for (start, end) in ranges.into_iter().rev() {
        output.replace_range(start..end, "");
    }
    output
}

fn tidy_removed_junk(input: &str) -> String {
    let mut output = input
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    loop {
        let before = output.clone();
        output = output
            .trim_matches(|character: char| {
                character.is_whitespace()
                    || matches!(character, ',' | ';' | ':' | '-' | '_' | '–' | '—')
            })
            .to_string();
        output = output.split_whitespace().collect::<Vec<_>>().join(" ");
        if output == before {
            break;
        }
    }

    output
}

fn tidy_name(
    input: &str,
    trim_ends: bool,
    collapse_spaces: bool,
    underscores_to_spaces: bool,
    comma_spacing: bool,
    remove_trailing_dot_or_space: bool,
) -> String {
    let mut output = input.to_string();
    if underscores_to_spaces {
        output = output.replace('_', " ");
    }
    if comma_spacing {
        let mut formatted = String::with_capacity(output.len());
        let mut characters = output.chars().peekable();
        while let Some(character) = characters.next() {
            if character == ',' {
                while formatted
                    .chars()
                    .next_back()
                    .is_some_and(char::is_whitespace)
                {
                    formatted.pop();
                }
                formatted.push(',');
                while characters.peek().is_some_and(|next| next.is_whitespace()) {
                    characters.next();
                }
                if characters.peek().is_some() {
                    formatted.push(' ');
                }
            } else {
                formatted.push(character);
            }
        }
        output = formatted;
    }
    if collapse_spaces {
        let mut collapsed = String::with_capacity(output.len());
        let mut previous_space = false;
        for character in output.chars() {
            if character.is_whitespace() {
                if !previous_space {
                    collapsed.push(' ');
                }
                previous_space = true;
            } else {
                collapsed.push(character);
                previous_space = false;
            }
        }
        output = collapsed;
    }
    if trim_ends {
        output = output.trim().to_string();
    }
    if remove_trailing_dot_or_space {
        output = output
            .trim_end_matches(|character| character == '.' || character == ' ')
            .to_string();
    }
    output
}

fn reorder_name(input: &str, direction: NameOrderDirection) -> (String, bool) {
    match direction {
        NameOrderDirection::LastFirstToFirstLast => {
            if input.matches(',').count() != 1 {
                return (input.to_string(), false);
            }
            let (last, first) = input.split_once(',').unwrap();
            let last = last.trim();
            let first = first.trim();
            if first.is_empty() || last.is_empty() {
                return (input.to_string(), false);
            }
            (format!("{first} {last}"), false)
        }
        NameOrderDirection::FirstLastToLastFirst => {
            if input.contains(',') {
                return (input.to_string(), false);
            }
            let words: Vec<&str> = input.split_whitespace().collect();
            if words.len() < 2 {
                return (input.to_string(), false);
            }
            let last = words[words.len() - 1];
            let first = words[..words.len() - 1].join(" ");
            (format!("{last}, {first}"), words.len() >= 3)
        }
    }
}

fn split_extension_for_validation(file_name: &str) -> (&str, &str) {
    split_extension(file_name)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameSource {
    pub path: String,
    pub folder: String,
    pub name: String,
    pub size_bytes: u64,
    pub modified_unix_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExistingFile {
    pub path: String,
    pub folder: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanStatus {
    WillChange,
    Unchanged,
    Conflict,
    Problem,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanCounts {
    pub will_change: usize,
    pub unchanged: usize,
    pub conflicts: usize,
    pub problems: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedRename {
    pub path: String,
    pub folder: String,
    pub old_name: String,
    pub new_name: String,
    pub size_bytes: u64,
    pub modified_unix_ms: u64,
    pub status: PlanStatus,
    pub reason: Option<String>,
    pub low_confidence: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenamePlan {
    pub rows: Vec<PlannedRename>,
    pub counts: PlanCounts,
}

/// Creates a preview and marks all invalid or colliding destinations.
///
/// `existing_files` must contain every file in the source folders, including
/// files outside the selected rename set. Paths are compared case-insensitively
/// using Windows path conventions.
pub fn plan_renames(
    files: &[RenameSource],
    existing_files: &[ExistingFile],
    rules: &RenameRules,
) -> RenamePlan {
    let proposals: Vec<TransformResult> = files
        .iter()
        .map(|file| transform_name(&file.name, rules))
        .collect();
    plan_proposed_names(files, &proposals, existing_files)
}

fn plan_proposed_names(
    files: &[RenameSource],
    proposals: &[TransformResult],
    existing_files: &[ExistingFile],
) -> RenamePlan {
    let mut rows: Vec<PlannedRename> = files
        .iter()
        .zip(proposals)
        .map(|(file, transformed)| {
            let mut row = PlannedRename {
                path: file.path.clone(),
                folder: file.folder.clone(),
                old_name: file.name.clone(),
                new_name: transformed.file_name.clone(),
                size_bytes: file.size_bytes,
                modified_unix_ms: file.modified_unix_ms,
                status: PlanStatus::WillChange,
                reason: None,
                low_confidence: transformed.low_confidence,
            };
            match validate_destination(&row.folder, &row.old_name, &row.new_name) {
                Some(reason) => {
                    row.status = PlanStatus::Problem;
                    row.reason = Some(reason);
                }
                None if row.old_name == row.new_name => row.status = PlanStatus::Unchanged,
                None => {}
            }
            row
        })
        .collect();

    let mut target_indices: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (index, row) in rows.iter().enumerate() {
        if row.status == PlanStatus::WillChange {
            target_indices
                .entry((
                    normalize_windows_path(&row.folder),
                    row.new_name.to_lowercase(),
                ))
                .or_default()
                .push(index);
        }
    }
    for indices in target_indices.values().filter(|indices| indices.len() > 1) {
        for &index in indices {
            mark_conflict(
                &mut rows[index],
                "Multiple files in this folder would have the same name.",
            );
        }
    }

    let candidate_indices: HashMap<String, usize> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| (normalize_windows_path(&row.path), index))
        .collect();
    let mut occupied_indices: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (index, existing) in existing_files.iter().enumerate() {
        occupied_indices
            .entry((
                normalize_windows_path(&existing.folder),
                existing.name.to_lowercase(),
            ))
            .or_default()
            .push(index);
    }

    let mut dependents = vec![Vec::new(); rows.len()];
    for index in 0..rows.len() {
        if rows[index].status != PlanStatus::WillChange {
            continue;
        }
        let key = (
            normalize_windows_path(&rows[index].folder),
            rows[index].new_name.to_lowercase(),
        );
        let Some(owners) = occupied_indices.get(&key) else {
            continue;
        };
        let own_path = normalize_windows_path(&rows[index].path);
        for &owner_index in owners {
            let owner = &existing_files[owner_index];
            let owner_path = normalize_windows_path(&owner.path);
            if owner_path == own_path {
                continue;
            }
            match candidate_indices.get(&owner_path).copied() {
                Some(owner_row) if rows[owner_row].status == PlanStatus::WillChange => {
                    dependents[owner_row].push(index);
                }
                _ => mark_conflict(
                    &mut rows[index],
                    "The target name is already occupied by a file that will not be renamed.",
                ),
            }
        }
    }

    let mut blocked: VecDeque<usize> = rows
        .iter()
        .enumerate()
        .filter_map(|(index, row)| (row.status == PlanStatus::Conflict).then_some(index))
        .collect();
    while let Some(blocked_owner) = blocked.pop_front() {
        for &dependent in &dependents[blocked_owner] {
            if rows[dependent].status == PlanStatus::WillChange {
                mark_conflict(
                    &mut rows[dependent],
                    "The target name is occupied by a file whose rename cannot proceed.",
                );
                blocked.push_back(dependent);
            }
        }
    }

    let mut counts = PlanCounts::default();
    for row in &rows {
        match row.status {
            PlanStatus::WillChange => counts.will_change += 1,
            PlanStatus::Unchanged => counts.unchanged += 1,
            PlanStatus::Conflict => counts.conflicts += 1,
            PlanStatus::Problem => counts.problems += 1,
        }
    }
    RenamePlan { rows, counts }
}

fn mark_conflict(row: &mut PlannedRename, reason: &str) {
    if row.status == PlanStatus::WillChange {
        row.status = PlanStatus::Conflict;
        row.reason = Some(reason.to_string());
    }
}

fn validate_destination(folder: &str, old_name: &str, name: &str) -> Option<String> {
    let old_extension = split_extension_for_validation(old_name).1;
    let stem = if old_extension.is_empty() || name.len() < old_extension.len() {
        split_extension_for_validation(name).0
    } else {
        let extension_start = name.len() - old_extension.len();
        match name.get(extension_start..) {
            Some(extension) if extension.eq_ignore_ascii_case(old_extension) => {
                &name[..extension_start]
            }
            _ => split_extension_for_validation(name).0,
        }
    };
    if stem.is_empty() {
        return Some("The resulting name cannot be empty.".to_string());
    }
    if name.chars().any(|character| {
        character.is_control()
            || matches!(
                character,
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
            )
    }) {
        return Some("The name contains a character that Windows does not allow.".to_string());
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Some("Windows names cannot end with a dot or a space.".to_string());
    }
    if is_reserved_name(name) {
        return Some("The name is reserved by Windows.".to_string());
    }
    if name.encode_utf16().count() > 255 {
        return Some("The name exceeds Windows' 255-character file-name limit.".to_string());
    }

    let separator = if folder.ends_with('\\') || folder.ends_with('/') {
        ""
    } else {
        "\\"
    };
    let full_path = format!("{folder}{separator}{name}");
    if full_path.encode_utf16().count() > 32_766 {
        return Some("The full path exceeds Windows' maximum supported length.".to_string());
    }
    None
}

fn is_reserved_name(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches([' ', '.'])
        .to_uppercase();
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || matches!(
            base.as_str(),
            "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
                | "COM¹"
                | "COM²"
                | "COM³"
                | "LPT¹"
                | "LPT²"
                | "LPT³"
        )
}

fn normalize_windows_path(path: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalize::{NoiseWords, DEFAULT_NOISE_WORDS};

    fn rule(operation: RenameOperation) -> RenameRule {
        RenameRule {
            enabled: true,
            operation,
        }
    }

    fn with_rule(operation: RenameOperation) -> RenameRules {
        let mut rules = RenameRules::default();
        rules.rules = vec![rule(operation)];
        rules
    }

    fn source(path: &str, folder: &str, name: &str) -> RenameSource {
        RenameSource {
            path: path.to_string(),
            folder: folder.to_string(),
            name: name.to_string(),
            size_bytes: 10,
            modified_unix_ms: 123,
        }
    }

    fn existing(path: &str, folder: &str, name: &str) -> ExistingFile {
        ExistingFile {
            path: path.to_string(),
            folder: folder.to_string(),
            name: name.to_string(),
        }
    }

    fn case_rule(mode: CaseMode) -> RenameOperation {
        RenameOperation::ChangeCase { mode }
    }

    #[test]
    fn case_modes_preserve_the_extension_and_required_examples() {
        assert_eq!(
            transform_name(
                "mamal, elepant.xlsx",
                &with_rule(case_rule(CaseMode::TitleCase))
            )
            .file_name,
            "Mamal, Elepant.xlsx"
        );
        assert_eq!(
            transform_name(
                "mamal, elepant.xlsx",
                &with_rule(case_rule(CaseMode::Uppercase))
            )
            .file_name,
            "MAMAL, ELEPANT.xlsx"
        );
        assert_eq!(
            transform_name(
                "mamal, elepant.xlsx",
                &with_rule(case_rule(CaseMode::Lowercase))
            )
            .file_name,
            "mamal, elepant.xlsx"
        );
        assert_eq!(
            transform_name(
                "ABAD, RANDOLPH P.xlsx",
                &with_rule(case_rule(CaseMode::TitleCase))
            )
            .file_name,
            "Abad, Randolph P.xlsx"
        );
        assert_eq!(
            transform_name(
                "mAMAL ELEPANT.xlsx",
                &with_rule(case_rule(CaseMode::SentenceCase))
            )
            .file_name,
            "Mamal elepant.xlsx"
        );
    }

    #[test]
    fn specification_examples_print_actual_rule_outputs() {
        let cases = [
            (
                "mamal, elepant.xlsx",
                CaseMode::TitleCase,
                "Mamal, Elepant.xlsx",
            ),
            (
                "mamal, elepant.xlsx",
                CaseMode::Uppercase,
                "MAMAL, ELEPANT.xlsx",
            ),
            (
                "mamal, elepant.xlsx",
                CaseMode::Lowercase,
                "mamal, elepant.xlsx",
            ),
            (
                "mamal, elepant.xlsx",
                CaseMode::SentenceCase,
                "Mamal, elepant.xlsx",
            ),
            (
                "ABAD, RANDOLPH P.xlsx",
                CaseMode::TitleCase,
                "Abad, Randolph P.xlsx",
            ),
            (
                "o'brien, sean.xlsx",
                CaseMode::TitleCase,
                "O'Brien, Sean.xlsx",
            ),
            (
                "smith-jones, anna.xlsx",
                CaseMode::TitleCase,
                "Smith-Jones, Anna.xlsx",
            ),
        ];
        for (input, mode, expected) in cases {
            let result = transform_name(input, &with_rule(case_rule(mode)));
            println!("{input} [{mode:?}] -> {}", result.file_name);
            assert_eq!(result.file_name, expected);
        }

        let add_text = with_rule(RenameOperation::AddText {
            text: "lolipop".to_string(),
            position: TextPosition::Start,
            separator: " ".to_string(),
        });
        for input in ["zander.xlsx", "lander.xlsx"] {
            let result = transform_name(input, &add_text);
            println!("{input} [Add text at start] -> {}", result.file_name);
            assert_eq!(result.file_name, format!("lolipop {input}"));
        }

        let last_first = with_rule(RenameOperation::NameOrder {
            direction: NameOrderDirection::LastFirstToFirstLast,
        });
        let result = transform_name("Rey, Martin.xlsx", &last_first);
        println!("Rey, Martin.xlsx [Last, First] -> {}", result.file_name);
        assert_eq!(result.file_name, "Martin Rey.xlsx");

        let first_last = with_rule(RenameOperation::NameOrder {
            direction: NameOrderDirection::FirstLastToLastFirst,
        });
        let result = transform_name("Martin Rey.xlsx", &first_last);
        println!("Martin Rey.xlsx [First Last] -> {}", result.file_name);
        assert_eq!(result.file_name, "Rey, Martin.xlsx");
        let result = transform_name("Martin P Rey.xlsx", &first_last);
        println!(
            "Martin P Rey.xlsx [First Last, low confidence={}] -> {}",
            result.low_confidence, result.file_name
        );
        assert_eq!(result.file_name, "Rey, Martin P.xlsx");
        assert!(result.low_confidence);

        for (mode, expected) in [
            (CaseMode::Uppercase, "ÑANDÚ, JOSÉ.xlsx"),
            (CaseMode::Lowercase, "ñandú, josé.xlsx"),
            (CaseMode::TitleCase, "Ñandú, José.xlsx"),
        ] {
            let result = transform_name("Ñandú, José.xlsx", &with_rule(case_rule(mode)));
            println!("Ñandú, José.xlsx [{mode:?}] -> {}", result.file_name);
            assert_eq!(result.file_name, expected);
        }

        let remove_junk = with_rule(RenameOperation::RemoveJunk {
            remove_copy_markers: true,
            words: Vec::new(),
        });
        let result = transform_name("Report (1) - Copy.xlsx", &remove_junk);
        println!(
            "Report (1) - Copy.xlsx [Remove junk] -> {}",
            result.file_name
        );
        assert_eq!(result.file_name, "Report.xlsx");

        let tidy = with_rule(RenameOperation::Tidy {
            trim_ends: true,
            collapse_spaces: true,
            underscores_to_spaces: false,
            comma_spacing: false,
            remove_trailing_dot_or_space: true,
        });
        let result = transform_name("  spaced   name .xlsx", &tidy);
        println!("  spaced   name .xlsx [Tidy] -> {}", result.file_name);
        assert_eq!(result.file_name, "spaced name.xlsx");
    }

    #[test]
    fn title_case_handles_accents_apostrophes_hyphens_initials_and_suffixes() {
        let rules = with_rule(case_rule(CaseMode::TitleCase));
        assert_eq!(
            transform_name("ñINO O'BRIEN.xlsx", &rules).file_name,
            "Ñino O'Brien.xlsx"
        );
        assert_eq!(
            transform_name("SMITH-JONES JR III IV.xlsx", &rules).file_name,
            "Smith-Jones Jr III IV.xlsx"
        );
        assert_eq!(
            transform_name("RANDOLPH P. ABAD.xlsx", &rules).file_name,
            "Randolph P. Abad.xlsx"
        );
    }

    #[test]
    fn keep_as_written_and_particles_override_title_case() {
        let mut rules = with_rule(case_rule(CaseMode::TitleCase));
        rules.keep_as_written = vec!["McDonald".to_string(), "DeLeon".to_string()];
        rules.lowercase_particles = true;
        rules.particles = vec!["de la".to_string(), "van".to_string()];

        assert_eq!(
            transform_name("mCDONALD DELEON JUAN DE LA CRUZ VAN DYKE.xlsx", &rules).file_name,
            "McDonald DeLeon Juan de la Cruz van Dyke.xlsx"
        );
        assert_eq!(
            transform_name("DE LA CRUZ.xlsx", &rules).file_name,
            "De La Cruz.xlsx"
        );

        let particles_off = with_rule(case_rule(CaseMode::TitleCase));
        assert_eq!(
            transform_name("JUAN DE LA CRUZ.xlsx", &particles_off).file_name,
            "Juan De La Cruz.xlsx"
        );
    }

    #[test]
    fn rename_defaults_are_disabled_and_junk_words_are_separate_from_matching_noise_words() {
        let rules = RenameRules::default();
        assert!(rules.rules.iter().all(|rule| !rule.enabled));
        assert_eq!(
            transform_name("Mixed Case.xlsx", &rules).file_name,
            "Mixed Case.xlsx"
        );

        let remove_words = match &rules.rules[3].operation {
            RenameOperation::RemoveJunk { words, .. } => words,
            _ => panic!("the default fourth operation must remove junk"),
        };
        assert_eq!(
            remove_words,
            &DEFAULT_NOISE_WORDS
                .iter()
                .map(|word| (*word).to_string())
                .collect::<Vec<_>>()
        );
        let matching_words = NoiseWords::defaults();
        assert!(matching_words.contains("service"));
        assert!(remove_words.iter().any(|word| word == "service"));

        let mut edited_rules = rules;
        if let RenameOperation::RemoveJunk { words, .. } = &mut edited_rules.rules[3].operation {
            words.clear();
        }
        assert!(matching_words.contains("service"));
    }

    #[test]
    fn rule_order_and_add_text_positions_are_respected() {
        let rules = RenameRules {
            rules: vec![
                rule(case_rule(CaseMode::Uppercase)),
                rule(RenameOperation::AddText {
                    text: "Archive".to_string(),
                    position: TextPosition::Start,
                    separator: " ".to_string(),
                }),
            ],
            ..RenameRules::default()
        };
        assert_eq!(
            transform_name("zander.xlsx", &rules).file_name,
            "Archive ZANDER.xlsx"
        );

        let add_end = with_rule(RenameOperation::AddText {
            text: "Final".to_string(),
            position: TextPosition::End,
            separator: "_".to_string(),
        });
        assert_eq!(
            transform_name("zander.xlsx", &add_end).file_name,
            "zander_Final.xlsx"
        );
    }

    #[test]
    fn find_replace_supports_case_and_whole_word_options_and_empty_find_is_safe() {
        let replace = with_rule(RenameOperation::FindReplace {
            find: "record".to_string(),
            replacement: String::new(),
            match_case: false,
            whole_word: true,
        });
        assert_eq!(
            transform_name("Record recordkeeper RECORD.docx", &replace).file_name,
            " recordkeeper .docx"
        );

        let repeated = with_rule(RenameOperation::FindReplace {
            find: "a".to_string(),
            replacement: "x".to_string(),
            match_case: false,
            whole_word: false,
        });
        assert_eq!(transform_name("AaA.docx", &repeated).file_name, "xxx.docx");

        let match_case = with_rule(RenameOperation::FindReplace {
            find: "record".to_string(),
            replacement: "entry".to_string(),
            match_case: true,
            whole_word: false,
        });
        assert_eq!(
            transform_name("Record record RECORD.docx", &match_case).file_name,
            "Record entry RECORD.docx"
        );

        let whole_word_off = with_rule(RenameOperation::FindReplace {
            find: "record".to_string(),
            replacement: "x".to_string(),
            match_case: false,
            whole_word: false,
        });
        assert_eq!(
            transform_name("record records recordkeeper.docx", &whole_word_off).file_name,
            "x xs xkeeper.docx"
        );

        let no_op = with_rule(RenameOperation::FindReplace {
            find: String::new(),
            replacement: "x".to_string(),
            match_case: false,
            whole_word: false,
        });
        assert_eq!(transform_name("name.docx", &no_op).file_name, "name.docx");
    }

    #[test]
    fn remove_junk_and_tidy_are_configurable() {
        let rules = RenameRules {
            rules: vec![
                rule(RenameOperation::RemoveJunk {
                    remove_copy_markers: true,
                    words: vec!["service".to_string()],
                }),
                rule(RenameOperation::Tidy {
                    trim_ends: true,
                    collapse_spaces: true,
                    underscores_to_spaces: true,
                    comma_spacing: true,
                    remove_trailing_dot_or_space: true,
                }),
            ],
            ..RenameRules::default()
        };
        assert_eq!(
            transform_name(
                "  copy of  smith__jones - Copy (1) , service.  .xlsx",
                &rules
            )
            .file_name,
            "smith jones,.xlsx"
        );
    }

    #[test]
    fn remove_junk_options_can_be_enabled_independently() {
        let markers_only = with_rule(RenameOperation::RemoveJunk {
            remove_copy_markers: true,
            words: Vec::new(),
        });
        assert_eq!(
            transform_name("Report (1) - Copy.xlsx", &markers_only).file_name,
            "Report.xlsx"
        );

        let words_only = with_rule(RenameOperation::RemoveJunk {
            remove_copy_markers: false,
            words: vec!["service".to_string()],
        });
        assert_eq!(
            transform_name("Service Record.xlsx", &words_only).file_name,
            "Record.xlsx"
        );
        assert_eq!(
            transform_name("Report, (1) - Copy.xlsx", &markers_only).file_name,
            "Report.xlsx"
        );
        assert_eq!(
            transform_name(
                "Report - Service.xlsx",
                &with_rule(RenameOperation::RemoveJunk {
                    remove_copy_markers: false,
                    words: vec!["service".to_string()],
                })
            )
            .file_name,
            "Report.xlsx"
        );
    }

    #[test]
    fn remove_junk_tidy_leftovers_without_tidy_rule() {
        let markers_only = with_rule(RenameOperation::RemoveJunk {
            remove_copy_markers: true,
            words: Vec::new(),
        });
        assert_eq!(
            transform_name("Report (1) - Copy.xlsx", &markers_only).file_name,
            "Report.xlsx"
        );

        let words_only = with_rule(RenameOperation::RemoveJunk {
            remove_copy_markers: false,
            words: vec!["service".to_string(), "record".to_string()],
        });
        assert_eq!(
            transform_name("Report - Service - Record.xlsx", &words_only).file_name,
            "Report.xlsx"
        );
        assert_eq!(
            transform_name("Service - Report - Record.xlsx", &words_only).file_name,
            "Report.xlsx"
        );
        assert_eq!(
            transform_name("Report Service Record Name.xlsx", &words_only).file_name,
            "Report Name.xlsx"
        );
    }

    #[test]
    fn each_tidy_option_works_independently() {
        let cases = [
            (
                "  name  ",
                RenameOperation::Tidy {
                    trim_ends: true,
                    collapse_spaces: false,
                    underscores_to_spaces: false,
                    comma_spacing: false,
                    remove_trailing_dot_or_space: false,
                },
                "name",
            ),
            (
                "a   b",
                RenameOperation::Tidy {
                    trim_ends: false,
                    collapse_spaces: true,
                    underscores_to_spaces: false,
                    comma_spacing: false,
                    remove_trailing_dot_or_space: false,
                },
                "a b",
            ),
            (
                "a_b",
                RenameOperation::Tidy {
                    trim_ends: false,
                    collapse_spaces: false,
                    underscores_to_spaces: true,
                    comma_spacing: false,
                    remove_trailing_dot_or_space: false,
                },
                "a b",
            ),
            (
                "a  ,b ,  c",
                RenameOperation::Tidy {
                    trim_ends: false,
                    collapse_spaces: false,
                    underscores_to_spaces: false,
                    comma_spacing: true,
                    remove_trailing_dot_or_space: false,
                },
                "a, b, c",
            ),
            (
                "name. .xlsx",
                RenameOperation::Tidy {
                    trim_ends: false,
                    collapse_spaces: false,
                    underscores_to_spaces: false,
                    comma_spacing: false,
                    remove_trailing_dot_or_space: true,
                },
                "name.xlsx",
            ),
        ];
        for (input, operation, expected) in cases {
            assert_eq!(
                transform_name(input, &with_rule(operation)).file_name,
                expected
            );
        }
    }

    #[test]
    fn name_order_only_changes_matching_patterns_and_flags_ambiguous_names() {
        let last_first = with_rule(RenameOperation::NameOrder {
            direction: NameOrderDirection::LastFirstToFirstLast,
        });
        assert_eq!(
            transform_name("Abad, Randolph P.xlsx", &last_first).file_name,
            "Randolph P Abad.xlsx"
        );
        assert_eq!(
            transform_name("No comma.xlsx", &last_first).file_name,
            "No comma.xlsx"
        );
        assert_eq!(
            transform_name("A, B, C.xlsx", &last_first).file_name,
            "A, B, C.xlsx"
        );

        let first_last = with_rule(RenameOperation::NameOrder {
            direction: NameOrderDirection::FirstLastToLastFirst,
        });
        let simple = transform_name("Randolph Abad.xlsx", &first_last);
        assert_eq!(simple.file_name, "Abad, Randolph.xlsx");
        assert!(!simple.low_confidence);

        let ambiguous = transform_name("Randolph P Abad.xlsx", &first_last);
        assert_eq!(ambiguous.file_name, "Abad, Randolph P.xlsx");
        assert!(ambiguous.low_confidence);
        assert_eq!(
            transform_name("Single.xlsx", &first_last).file_name,
            "Single.xlsx"
        );
    }

    #[test]
    fn lowercase_extension_is_independent_and_disabled_by_default() {
        assert_eq!(
            transform_name("Name.XLSX", &RenameRules::default()).file_name,
            "Name.XLSX"
        );
        assert_eq!(
            transform_name("Name.XLSX", &with_rule(RenameOperation::LowercaseExtension)).file_name,
            "Name.xlsx"
        );
    }

    #[test]
    fn planner_reports_unchanged_invalid_reserved_and_long_names() {
        let rules = with_rule(RenameOperation::AddText {
            text: String::new(),
            position: TextPosition::Start,
            separator: " ".to_string(),
        });
        let plan = plan_renames(
            &[
                source("C:\\f\\same.xlsx", "C:\\f", "same.xlsx"),
                source("C:\\f\\bad?.xlsx", "C:\\f", "bad?.xlsx"),
                source("C:\\f\\CON.xlsx", "C:\\f", "CON.xlsx"),
                source(
                    &format!("C:\\{}\\long.xlsx", "x".repeat(32_760)),
                    &format!("C:\\{}", "x".repeat(32_760)),
                    "long.xlsx",
                ),
            ],
            &[],
            &rules,
        );
        assert_eq!(plan.counts.unchanged, 1);
        assert_eq!(plan.counts.problems, 3);
        assert_eq!(
            plan.rows[1].reason.as_deref(),
            Some("The name contains a character that Windows does not allow.")
        );
        assert_eq!(
            plan.rows[2].reason.as_deref(),
            Some("The name is reserved by Windows.")
        );
        assert!(plan.rows[3]
            .reason
            .as_deref()
            .unwrap()
            .contains("full path"));
    }

    #[test]
    fn planner_rejects_trailing_dots_spaces_and_overlong_components() {
        let files = [
            source("C:\\f\\bad.", "C:\\f", "bad."),
            source("C:\\f\\bad-space ", "C:\\f", "bad-space "),
            source("C:\\f\\name", "C:\\f", "name"),
        ];
        let proposals = [
            TransformResult {
                file_name: "bad.".to_string(),
                low_confidence: false,
            },
            TransformResult {
                file_name: "bad-space ".to_string(),
                low_confidence: false,
            },
            TransformResult {
                file_name: format!("{}.xlsx", "x".repeat(256)),
                low_confidence: false,
            },
        ];
        let plan = plan_proposed_names(&files, &proposals, &[]);
        assert_eq!(plan.counts.problems, 3);
        assert!(plan.rows[0]
            .reason
            .as_deref()
            .unwrap()
            .contains("cannot end with"));
        assert!(plan.rows[1]
            .reason
            .as_deref()
            .unwrap()
            .contains("cannot end with"));
        assert!(plan.rows[2]
            .reason
            .as_deref()
            .unwrap()
            .contains("255-character"));
    }

    #[test]
    fn planner_reports_empty_names_as_problems() {
        let rules = with_rule(RenameOperation::FindReplace {
            find: "name".to_string(),
            replacement: String::new(),
            match_case: true,
            whole_word: false,
        });
        let plan = plan_renames(
            &[source("C:\\f\\name.xlsx", "C:\\f", "name.xlsx")],
            &[],
            &rules,
        );
        assert_eq!(plan.rows[0].status, PlanStatus::Problem);
        assert_eq!(
            plan.rows[0].reason.as_deref(),
            Some("The resulting name cannot be empty.")
        );
    }

    #[test]
    fn planner_rejects_reserved_windows_device_names() {
        let plan = plan_renames(
            &[
                source("C:\\f\\con.xlsx", "C:\\f", "con.xlsx"),
                source("C:\\f\\nul.docx", "C:\\f", "nul.docx"),
                source("C:\\f\\com1.txt", "C:\\f", "com1.txt"),
                source("C:\\f\\lpt9.xls", "C:\\f", "lpt9.xls"),
            ],
            &[],
            &RenameRules::default(),
        );
        assert_eq!(plan.counts.problems, 4);
        assert!(plan
            .rows
            .iter()
            .all(|row| row.reason.as_deref() == Some("The name is reserved by Windows.")));
    }

    #[test]
    fn planner_detects_case_insensitive_duplicate_destinations() {
        let rules = with_rule(RenameOperation::AddText {
            text: "x".to_string(),
            position: TextPosition::Start,
            separator: String::new(),
        });
        let plan = plan_renames(
            &[
                source("C:\\f\\a.xlsx", "C:\\f", "a.xlsx"),
                source("C:\\f\\A.xlsx", "C:\\f", "A.xlsx"),
            ],
            &[],
            &rules,
        );
        assert_eq!(plan.counts.conflicts, 2);
        assert!(plan
            .rows
            .iter()
            .all(|row| row.reason.as_deref().unwrap().contains("same name")));

        let different_folders = [
            source("C:\\first\\a.xlsx", "C:\\first", "a.xlsx"),
            source("C:\\second\\b.xlsx", "C:\\second", "b.xlsx"),
        ];
        let same_target = [
            TransformResult {
                file_name: "shared.xlsx".to_string(),
                low_confidence: false,
            },
            TransformResult {
                file_name: "SHARED.xlsx".to_string(),
                low_confidence: false,
            },
        ];
        let separate_folders = plan_proposed_names(&different_folders, &same_target, &[]);
        assert_eq!(separate_folders.counts.will_change, 2);
    }

    #[test]
    fn planner_detects_external_occupants_but_not_its_own_case_only_rename() {
        let rules = with_rule(case_rule(CaseMode::TitleCase));
        let plan = plan_renames(
            &[
                source("C:\\f\\mamal.xlsx", "C:\\f", "mamal.xlsx"),
                source("C:\\f\\Other.xlsx", "C:\\f", "Other.xlsx"),
            ],
            &[
                existing("C:\\f\\mamal.xlsx", "C:\\f", "mamal.xlsx"),
                existing("C:\\f\\taken.xlsx", "C:\\f", "Taken.xlsx"),
            ],
            &rules,
        );
        assert_eq!(plan.rows[0].new_name, "Mamal.xlsx");
        assert_eq!(plan.rows[0].status, PlanStatus::WillChange);
        assert_eq!(plan.rows[0].reason, None);
        assert_eq!(plan.rows[1].status, PlanStatus::Unchanged);

        let conflict_rules = with_rule(RenameOperation::FindReplace {
            find: "a".to_string(),
            replacement: "Taken".to_string(),
            match_case: true,
            whole_word: false,
        });
        let conflict = plan_renames(
            &[source("C:\\f\\a.xlsx", "C:\\f", "a.xlsx")],
            &[existing("C:\\f\\taken.xlsx", "C:\\f", "Taken.xlsx")],
            &conflict_rules,
        );
        assert_eq!(conflict.rows[0].status, PlanStatus::Conflict);
    }

    #[test]
    fn planner_detects_external_targets_that_differ_only_by_case() {
        let files = [source("C:\\f\\a.xlsx", "C:\\f", "a.xlsx")];
        let proposals = [TransformResult {
            file_name: "TaRgEt.xlsx".to_string(),
            low_confidence: false,
        }];
        let occupied = [existing("C:\\f\\target.XLSX", "C:\\f", "target.XLSX")];
        let plan = plan_proposed_names(&files, &proposals, &occupied);
        assert_eq!(plan.rows[0].status, PlanStatus::Conflict);
        assert!(plan.rows[0]
            .reason
            .as_deref()
            .unwrap()
            .contains("already occupied"));
    }

    #[test]
    fn planner_blocks_a_target_owned_by_an_unchanged_batch_file() {
        let files = [
            source("C:\\f\\a.xlsx", "C:\\f", "a.xlsx"),
            source("C:\\f\\b.xlsx", "C:\\f", "b.xlsx"),
        ];
        let proposals = [
            TransformResult {
                file_name: "b.xlsx".to_string(),
                low_confidence: false,
            },
            TransformResult {
                file_name: "b.xlsx".to_string(),
                low_confidence: false,
            },
        ];
        let existing = [
            existing("C:\\f\\a.xlsx", "C:\\f", "a.xlsx"),
            existing("C:\\f\\b.xlsx", "C:\\f", "b.xlsx"),
        ];
        let plan = plan_proposed_names(&files, &proposals, &existing);
        assert_eq!(plan.rows[0].status, PlanStatus::Conflict);
        assert_eq!(plan.rows[1].status, PlanStatus::Unchanged);
    }

    #[test]
    fn planner_allows_swaps_and_chains_but_blocks_dependencies_on_a_conflict() {
        let swap_files = [
            source("C:\\f\\a.xlsx", "C:\\f", "a.xlsx"),
            source("C:\\f\\b.xlsx", "C:\\f", "b.xlsx"),
        ];
        let swap_rules = RenameRules {
            rules: vec![
                rule(RenameOperation::FindReplace {
                    find: "a".to_string(),
                    replacement: "__swap__".to_string(),
                    match_case: true,
                    whole_word: false,
                }),
                rule(RenameOperation::FindReplace {
                    find: "b".to_string(),
                    replacement: "a".to_string(),
                    match_case: true,
                    whole_word: false,
                }),
                rule(RenameOperation::FindReplace {
                    find: "__swap__".to_string(),
                    replacement: "b".to_string(),
                    match_case: true,
                    whole_word: false,
                }),
            ],
            ..RenameRules::default()
        };
        let swap = plan_renames(
            &swap_files,
            &[
                existing("C:\\f\\a.xlsx", "C:\\f", "a.xlsx"),
                existing("C:\\f\\b.xlsx", "C:\\f", "b.xlsx"),
            ],
            &swap_rules,
        );
        println!(
            "swap plan: {:?}",
            swap.rows
                .iter()
                .map(|row| (&row.old_name, &row.new_name, row.status))
                .collect::<Vec<_>>()
        );
        assert_eq!(swap.counts.will_change, 2);

        let chain_files = [
            source("C:\\f\\a.xlsx", "C:\\f", "a.xlsx"),
            source("C:\\f\\b.xlsx", "C:\\f", "b.xlsx"),
        ];
        let chain_rules = RenameRules {
            rules: vec![
                rule(RenameOperation::FindReplace {
                    find: "a".to_string(),
                    replacement: "__chain__".to_string(),
                    match_case: true,
                    whole_word: false,
                }),
                rule(RenameOperation::FindReplace {
                    find: "b".to_string(),
                    replacement: "c".to_string(),
                    match_case: true,
                    whole_word: false,
                }),
                rule(RenameOperation::FindReplace {
                    find: "__chain__".to_string(),
                    replacement: "b".to_string(),
                    match_case: true,
                    whole_word: false,
                }),
            ],
            ..RenameRules::default()
        };
        let chain = plan_renames(
            &chain_files,
            &[
                existing("C:\\f\\a.xlsx", "C:\\f", "a.xlsx"),
                existing("C:\\f\\b.xlsx", "C:\\f", "b.xlsx"),
            ],
            &chain_rules,
        );
        println!(
            "chain plan: {:?}",
            chain
                .rows
                .iter()
                .map(|row| (&row.old_name, &row.new_name, row.status))
                .collect::<Vec<_>>()
        );
        assert_eq!(chain.counts.will_change, 2);

        let blocked_chain = plan_renames(
            &chain_files,
            &[
                existing("C:\\f\\a.xlsx", "C:\\f", "a.xlsx"),
                existing("C:\\f\\b.xlsx", "C:\\f", "b.xlsx"),
                existing("C:\\f\\c.xlsx", "C:\\f", "c.xlsx"),
            ],
            &chain_rules,
        );
        assert_eq!(blocked_chain.counts.conflicts, 2);
    }

    #[test]
    fn planner_normalizes_windows_device_paths_for_self_detection() {
        let rules = with_rule(case_rule(CaseMode::TitleCase));
        let plan = plan_renames(
            &[source(
                "\\\\?\\C:\\f\\mamal.xlsx",
                "\\\\?\\C:\\f",
                "mamal.xlsx",
            )],
            &[existing("C:\\f\\mamal.xlsx", "C:\\f", "mamal.xlsx")],
            &rules,
        );
        assert_eq!(plan.rows[0].status, PlanStatus::WillChange);
    }
}
