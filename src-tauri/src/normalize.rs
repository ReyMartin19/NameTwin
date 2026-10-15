use std::collections::BTreeSet;

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

pub const DEFAULT_NOISE_WORDS: &[&str] = &[
    "service", "record", "records", "sr", "copy", "final", "scanned", "scan", "scans", "updated",
    "latest", "new", "old", "file", "form", "employee", "emp",
];

const NAME_SUFFIXES: &[&str] = &["jr", "sr", "ii", "iii", "iv"];

/// A normalised, de-duplicated set of noise words.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoiseWords {
    words: BTreeSet<String>,
}

impl NoiseWords {
    pub fn new<I, S>(words: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut set = BTreeSet::new();
        for w in words {
            let cleaned = clean_word(w.as_ref());
            if !cleaned.is_empty() {
                set.insert(cleaned);
            }
        }
        NoiseWords { words: set }
    }

    pub fn defaults() -> Self {
        NoiseWords::new(DEFAULT_NOISE_WORDS.iter().copied())
    }

    pub fn contains(&self, word: &str) -> bool {
        self.words.contains(word)
    }

    pub fn iter(&self) -> impl Iterator<Item = &String> {
        self.words.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    pub fn len(&self) -> usize {
        self.words.len()
    }
}

/// Normalises a file stem into a groupable "name key".
///
/// The result is the sorted, space-joined set of name tokens that survive
/// cleaning. An empty result means the name could not be parsed.
pub fn name_key(file_stem: &str, noise: &NoiseWords) -> String {
    let decomposed = strip_diacritics(file_stem).to_lowercase();
    let without_copy_markers = strip_copy_markers(&decomposed);
    let spaced = replace_non_alphanumeric(&without_copy_markers);

    let mut tokens: Vec<String> = spaced
        .split_whitespace()
        .map(|t| t.to_string())
        .filter(|t| !is_droppable(t, noise))
        .collect();

    tokens.sort();
    tokens.dedup();
    tokens.join(" ")
}

/// Same as [`name_key`], but also derives a display name by title-casing
/// every token of the key.
pub fn display_name_from_key(key: &str) -> String {
    key.split_whitespace()
        .map(title_case)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Title-cases a single token, keeping interior apostrophes and hyphens.
pub fn title_case(token: &str) -> String {
    let mut out = String::with_capacity(token.len());
    let mut capitalise_next = true;

    for c in token.chars() {
        if c.is_alphanumeric() {
            if capitalise_next {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            capitalise_next = false;
        } else {
            out.push(c);
            capitalise_next = true;
        }
    }

    out
}

fn is_droppable(token: &str, noise: &NoiseWords) -> bool {
    if token.is_empty() {
        return true;
    }
    if noise.contains(token) {
        return true;
    }
    if NAME_SUFFIXES.contains(&token) {
        return true;
    }
    if is_year(token) {
        return true;
    }
    if is_version_token(token) {
        return true;
    }
    if token.chars().all(|c| c.is_numeric()) {
        return true;
    }
    token.chars().count() == 1
}

/// Matches version markers such as `v2`, `v10` (a `v` followed by one or more
/// digits). Always dropped, like years and pure numbers.
fn is_version_token(token: &str) -> bool {
    match token.strip_prefix('v') {
        Some(rest) => !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()),
        None => false,
    }
}

fn is_year(token: &str) -> bool {
    if token.len() != 4 {
        return false;
    }
    match token.parse::<u32>() {
        Ok(year) => (1900..=2099).contains(&year),
        Err(_) => false,
    }
}

/// Decomposes to NFKD and removes combining marks, so `Nino` == `Nino`.
pub fn strip_diacritics(input: &str) -> String {
    input.nfkd().filter(|c| !is_combining_mark(*c)).collect()
}

fn clean_word(input: &str) -> String {
    replace_non_alphanumeric(&strip_diacritics(input).to_lowercase())
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_string()
}

fn replace_non_alphanumeric(input: &str) -> String {
    input
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect()
}

/// Removes copy markers such as "(1)", "(2)", "- copy", "copy of" and "copy".
fn strip_copy_markers(input: &str) -> String {
    let without_parenthesised_numbers = remove_parenthesised_numbers(input);

    let mut kept: Vec<String> = Vec::new();
    let mut expect_copy_preposition = false;

    for token in without_parenthesised_numbers.split_whitespace() {
        let (base, rest) = split_base(token);
        if base == "copy" && rest.trim_matches(|c: char| !c.is_alphanumeric()).chars().all(|c| c.is_ascii_digit()) {
            expect_copy_preposition = rest.is_empty();
            continue;
        }
        if expect_copy_preposition && base == "of" {
            expect_copy_preposition = false;
            continue;
        }
        expect_copy_preposition = false;
        kept.push(token.to_string());
    }

    kept.join(" ")
}

/// Removes `(1)`, `( 2 )`, `(1.0)` style copy counters.
fn remove_parenthesised_numbers(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < chars.len() {
        if chars[i] == '(' {
            if let Some(close) = find_closing_paren(&chars, i) {
                let inner: String = chars[i + 1..close]
                    .iter()
                    .copied()
                    .filter(|c| !c.is_whitespace() && *c != '.')
                    .collect();
                if !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit()) {
                    i = close + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }

    out
}

fn find_closing_paren(chars: &[char], open: usize) -> Option<usize> {
    chars
        .iter()
        .enumerate()
        .skip(open + 1)
        .find(|(_, c)| **c == ')')
        .map(|(idx, _)| idx)
}

/// Splits a raw token into its leading alphabetic part and the remainder,
/// ignoring any leading punctuation. `"(copy)12"` -> `("copy", ")12")`.
fn split_base(token: &str) -> (&str, &str) {
    let trimmed = token.trim_start_matches(|c: char| !c.is_alphanumeric());
    match trimmed.find(|c: char| !c.is_alphabetic()) {
        Some(idx) => (&trimmed[..idx], &trimmed[idx..]),
        None => (trimmed, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::classify;

    /// Normalises a full file name, or a bare name when it carries no
    /// supported document extension.
    fn key(file_name: &str) -> String {
        name_key(stem_of_for(file_name), &NoiseWords::defaults())
    }

    /// Strips the extension only when it is a supported document extension, so
    /// that a name such as "REY A. MARTIN Jr..docx" keeps its middle initial.
    fn stem_of_for(file_name: &str) -> &str {
        match file_name.rfind('.') {
            Some(idx) if classify(file_name).is_some() => &file_name[..idx],
            _ => file_name,
        }
    }

    #[test]
    fn all_acceptance_examples_share_one_key() {
        let expected = "martin rey";
        for name in [
            "Rey, Martin",
            "martin_rey",
            "Martin Rey - Service Record (1)",
            "REY A. MARTIN Jr.",
            "Rey Martin 2023 final",
        ] {
            assert_eq!(key(name), expected, "failed for {name:?}");
        }
    }

    #[test]
    fn examples_work_with_full_file_names() {
        for (file_name, expected) in [
            ("Rey, Martin.xlsx", "martin rey"),
            ("martin_rey.xlsx", "martin rey"),
            ("martin rey - Service Record (1).doc", "martin rey"),
            ("REY A. MARTIN Jr..docx", "martin rey"),
            ("Rey Martin 2023 final.docx", "martin rey"),
        ] {
            assert_eq!(key(file_name), expected, "failed for {file_name:?}");
        }
    }

    #[test]
    fn strips_diacritics() {
        assert_eq!(key("Martín"), "martin");
        assert_eq!(key("MARTÍN"), "martin");
        assert_eq!(key("Nino Peña"), "nino pena");
        assert_eq!(key("rey martín"), "martin rey");
    }

    #[test]
    fn drops_name_suffixes() {
        assert_eq!(key("Martin Rey Jr"), "martin rey");
        assert_eq!(key("Martin Rey Sr."), "martin rey");
        assert_eq!(key("Martin Rey II"), "martin rey");
        assert_eq!(key("Martin Rey III"), "martin rey");
        assert_eq!(key("Martin Rey IV"), "martin rey");
    }

    #[test]
    fn drops_copy_markers_in_many_shapes() {
        assert_eq!(key("Martin Rey (1)"), "martin rey");
        assert_eq!(key("Martin Rey ( 2 )"), "martin rey");
        assert_eq!(key("Martin Rey (1.0)"), "martin rey");
        assert_eq!(key("Martin Rey - copy"), "martin rey");
        assert_eq!(key("Copy of Martin Rey"), "martin rey");
        assert_eq!(key("Martin Rey COPY"), "martin rey");
        assert_eq!(key("Martin Rey copy2"), "martin rey");
        assert_eq!(key("Martin Rey (copy)"), "martin rey");
    }

    #[test]
    fn drops_noise_words_years_numbers_and_initials() {
        assert_eq!(key("Service Record 2021 Martin 5 Rey"), "martin rey");
        assert_eq!(key("Rey A. Martin.docx"), "martin rey");
        assert_eq!(key("M. Rey"), "rey");
        assert_eq!(key("Employee File Martin Rey 1999"), "martin rey");
        assert_eq!(key("martin_rey_scanned_final"), "martin rey");
        assert_eq!(key("martin_rey_scan_final"), "martin rey");
        assert_eq!(key("Martin Rey scans"), "martin rey");
    }

    #[test]
    fn drops_version_tokens() {
        assert_eq!(key("martin_rey_scan_final_v2"), "martin rey");
        assert_eq!(key("Martin Rey v10"), "martin rey");
        assert_eq!(key("v1 Martin Rey v2"), "martin rey");
    }

    #[test]
    fn version_dropping_needs_digits_after_v() {
        // A bare "v" is a single letter and a lone initial; "vue" and "ver"
        // are ordinary name tokens and must survive.
        assert_eq!(key("Martin Rey Vue"), "martin rey vue");
        assert_eq!(key("Martin Rey v"), "martin rey");
    }

    #[test]
    fn drops_all_pure_numbers_regardless_of_length() {
        // Step 6 drops every pure-number token, not only four-digit years.
        assert_eq!(key("Martin Rey 1899"), "martin rey");
        assert_eq!(key("Martin Rey 2100"), "martin rey");
        assert_eq!(key("Martin 12345 Rey"), "martin rey");
    }

    #[test]
    fn single_token_key_is_allowed() {
        assert_eq!(key("Madonna"), "madonna");
    }

    #[test]
    fn empty_after_cleaning() {
        assert_eq!(key("Service Record 2020"), "");
        assert_eq!(key("~~~~~"), "");
        assert_eq!(key(""), "");
        assert_eq!(key("(1) (2)"), "");
        assert_eq!(key("A. B. Jr."), "");
    }

    #[test]
    fn custom_noise_words_are_honoured() {
        let noise = NoiseWords::new(["rey", "service", "record"]);
        assert_eq!(name_key("Rey Martin service record", &noise), "martin");
        // a user-supplied list replaces the defaults entirely
        assert_eq!(
            name_key("Martin Final", &NoiseWords::new(["rey"])),
            "final martin"
        );
    }

    #[test]
    fn noise_words_are_normalised_when_built() {
        let noise = NoiseWords::new(["Service", "  FINAL  ", "Martín", ""]);
        assert!(noise.contains("service"));
        assert!(noise.contains("final"));
        assert!(noise.contains("martin"));
        assert_eq!(noise.len(), 3);
        assert!(NoiseWords::default().is_empty());
    }

    #[test]
    fn default_noise_word_list_matches_specification() {
        let expected = [
            "service", "record", "records", "sr", "copy", "final", "scanned", "scan", "scans",
            "updated", "latest", "new", "old", "file", "form", "employee", "emp",
        ];
        for word in expected {
            assert!(NoiseWords::defaults().contains(word), "missing {word}");
        }
        assert_eq!(NoiseWords::defaults().len(), expected.len());
    }

    #[test]
    fn tokens_are_sorted_and_deduplicated() {
        assert_eq!(key("rey rey martin"), "martin rey");
    }

    #[test]
    fn display_name_title_cases_the_key() {
        assert_eq!(display_name_from_key("martin rey"), "Martin Rey");
        assert_eq!(display_name_from_key("nino pena"), "Nino Pena");
        assert_eq!(display_name_from_key("rey"), "Rey");
        assert_eq!(display_name_from_key(""), "");
    }

    #[test]
    fn title_case_keeps_non_alphanumeric_parts() {
        assert_eq!(title_case("o'brien"), "O'Brien");
        assert_eq!(title_case("mary-jane"), "Mary-Jane");
        assert_eq!(title_case("MARTIN"), "Martin");
        assert_eq!(title_case("rey"), "Rey");
    }
}
