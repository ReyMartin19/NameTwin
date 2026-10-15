use std::io::Write;
use std::path::Path;

use time::format_description::well_known::Rfc3339;
use time::format_description::BorrowedFormatItem;
use time::macros::format_description;
use time::{OffsetDateTime, UtcOffset};

use crate::model::{BatchGroup, BatchResult, Group, ScanResult};

/// Column headers, in the order they are written.
pub const HEADERS: [&str; 10] = [
    "Group name",
    "Match type",
    "Confidence",
    "File name",
    "Folder path",
    "File type",
    "Extension",
    "Modified",
    "Size (bytes)",
    "Newest",
];

/// UTF-8 byte order mark. Excel needs it to read the file as UTF-8 instead of
/// the local code page, otherwise accented names come out as mojibake.
const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

/// Local time, minute precision, as requested for the Modified column.
const DATE_FORMAT: &[BorrowedFormatItem<'_>] =
    format_description!("[year]-[month]-[day] [hour]:[minute]");

/// The machine's current UTC offset, used to render modification times in local
/// time. Falls back to UTC when the offset cannot be determined.
pub fn local_offset() -> UtcOffset {
    OffsetDateTime::now_local()
        .map(|now| now.offset())
        .unwrap_or(UtcOffset::UTC)
}

/// Writes the whole result to `path` as CSV, with a UTF-8 BOM.
///
/// Everything in the result is exported; any search or type filter the UI is
/// showing is deliberately ignored, so the file always matches the scan.
pub fn write_csv(result: &ScanResult, path: &Path, offset: UtcOffset) -> Result<(), String> {
    let mut body = Vec::new();
    {
        let mut writer = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(&mut body);
        write_rows(&mut writer, result, offset).map_err(|e| e.to_string())?;
        writer.flush().map_err(|e| e.to_string())?;
    }

    let mut bytes = Vec::with_capacity(body.len() + UTF8_BOM.len());
    bytes.extend_from_slice(UTF8_BOM);
    bytes.extend_from_slice(&body);

    std::fs::write(path, bytes).map_err(|e| format!("could not write {}: {e}", path.display()))
}

/// Writes the header row, then every file of every exact group, then every
/// file of every possible group. One row per file.
fn write_rows<W: Write>(
    writer: &mut csv::Writer<W>,
    result: &ScanResult,
    offset: UtcOffset,
) -> csv::Result<()> {
    writer.write_record(HEADERS)?;

    for group in &result.exact_groups {
        write_group(writer, group, "exact", offset)?;
    }
    for group in &result.possible_groups {
        write_group(writer, group, "possible", offset)?;
    }

    Ok(())
}

/// Writes one row per file of a group, so a group's rows stay together.
fn write_group<W: Write>(
    writer: &mut csv::Writer<W>,
    group: &Group,
    match_type: &str,
    offset: UtcOffset,
) -> csv::Result<()> {
    let confidence = if group.low_confidence { "low" } else { "normal" };

    for file in &group.files {
        writer.write_record([
            sanitize_cell(&group.display_name),
            match_type.to_string(),
            confidence.to_string(),
            sanitize_cell(&file.name),
            sanitize_cell(&file.folder),
            file.kind.label().to_string(),
            sanitize_cell(&file.ext),
            format_local(&file.modified_iso, offset),
            file.size_bytes.to_string(),
            if file.is_newest { "yes" } else { "no" }.to_string(),
        ])?;
    }

    Ok(())
}

/// Column headers for the batch check: the duplicate finder's columns plus
/// which side each file came from, which section it is listed in, and whether
/// the group holds a strictly newer batch copy.
pub const BATCH_HEADERS: [&str; 13] = [
    "Group name",
    "Match type",
    "Confidence",
    "File name",
    "Folder path",
    "File type",
    "Extension",
    "Modified",
    "Size (bytes)",
    "Newest",
    "Source",
    "Section",
    "Batch newer",
];

/// Writes a batch result to `path` as CSV, with a UTF-8 BOM.
///
/// Sections are written in the order the UI shows them: matches, then possible
/// matches, then not-in-main. Everything is exported; the search, type filter
/// and "only where batch is newer" checkbox are deliberately ignored, so the
/// file always matches the scan.
pub fn write_batch_csv(
    result: &BatchResult,
    path: &Path,
    offset: UtcOffset,
) -> Result<(), String> {
    let mut body = Vec::new();
    {
        let mut writer = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(&mut body);
        write_batch_rows(&mut writer, result, offset).map_err(|e| e.to_string())?;
        writer.flush().map_err(|e| e.to_string())?;
    }

    let mut bytes = Vec::with_capacity(body.len() + UTF8_BOM.len());
    bytes.extend_from_slice(UTF8_BOM);
    bytes.extend_from_slice(&body);

    std::fs::write(path, bytes).map_err(|e| format!("could not write {}: {e}", path.display()))
}

fn write_batch_rows<W: Write>(
    writer: &mut csv::Writer<W>,
    result: &BatchResult,
    offset: UtcOffset,
) -> csv::Result<()> {
    writer.write_record(BATCH_HEADERS)?;

    for (groups, section, match_type) in [
        (&result.match_groups, "match", "exact"),
        (&result.possible_groups, "possible", "possible"),
        (&result.not_in_main, "not in main", "none"),
    ] {
        for group in groups {
            write_batch_group(writer, group, section, match_type, offset)?;
        }
    }

    Ok(())
}

fn write_batch_group<W: Write>(
    writer: &mut csv::Writer<W>,
    group: &BatchGroup,
    section: &str,
    match_type: &str,
    offset: UtcOffset,
) -> csv::Result<()> {
    let confidence = if group.low_confidence { "low" } else { "normal" };
    let newer = if group.batch_newer { "yes" } else { "no" };

    for file in &group.files {
        writer.write_record([
            sanitize_cell(&group.display_name),
            match_type.to_string(),
            confidence.to_string(),
            sanitize_cell(&file.name),
            sanitize_cell(&file.folder),
            file.kind.label().to_string(),
            sanitize_cell(&file.ext),
            format_local(&file.modified_iso, offset),
            file.size_bytes.to_string(),
            if file.is_newest { "yes" } else { "no" }.to_string(),
            file.source
                .map(|s| s.label())
                .unwrap_or("Main")
                .to_string(),
            section.to_string(),
            newer.to_string(),
        ])?;
    }

    Ok(())
}

/// Neutralises spreadsheet formula injection.
///
/// A cell starting with `=`, `+`, `-` or `@` is executed as a formula by Excel
/// and LibreOffice, so a file called `=cmd|...` could run on open. Prefixing a
/// single quote makes the cell inert text while still displaying the original
/// characters.
fn sanitize_cell(value: &str) -> String {
    match value.chars().next() {
        Some('=') | Some('+') | Some('-') | Some('@') => {
            let mut guarded = String::with_capacity(value.len() + 1);
            guarded.push('\'');
            guarded.push_str(value);
            guarded
        }
        _ => value.to_string(),
    }
}

/// Renders an RFC 3339 timestamp in local time, or an empty cell when the
/// timestamp is missing or malformed.
fn format_local(iso: &str, offset: UtcOffset) -> String {
    OffsetDateTime::parse(iso, &Rfc3339)
        .map(|dt| dt.to_offset(offset).format(DATE_FORMAT).unwrap_or_default())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FileEntry, FileKind, Group};

    struct TempDir(std::path::PathBuf);

    /// Distinguishes temp directories created by tests running in parallel.
    ///
    /// A bare timestamp is not enough: the system clock has coarse resolution on
    /// Windows, so two threads can read the same value and end up sharing one
    /// directory, which makes unrelated tests corrupt each other's files. The
    /// counter guarantees distinct names within the process.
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

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "nametwin-export-{tag}-{}",
                unique_suffix()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        fn path(&self, name: &str) -> std::path::PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn file(name: &str, folder: &str, iso: &str, size: u64, newest: bool) -> FileEntry {
        let ext = name.rsplit('.').next().unwrap_or("").to_string();
        FileEntry {
            name: name.to_string(),
            path: format!("{folder}\\{name}"),
            folder: folder.to_string(),
            kind: FileKind::from_ext(&ext).unwrap_or(FileKind::Excel),
            ext,
            modified_iso: iso.to_string(),
            size_bytes: size,
            is_newest: newest,
            source: None,
        }
    }

    fn group(display: &str, files: Vec<FileEntry>, low: bool) -> Group {
        Group {
            display_name: display.to_string(),
            key: display.to_lowercase().replace(' ', "-"),
            low_confidence: low,
            files,
        }
    }

    /// Writes a result and returns the parsed records plus the raw bytes.
    fn export(result: &ScanResult) -> (Vec<csv::StringRecord>, Vec<u8>) {
        let dir = TempDir::new("records");
        let path = dir.path("out.csv");
        write_csv(result, &path, UtcOffset::UTC).unwrap();

        let bytes = std::fs::read(&path).unwrap();
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(false)
            .from_reader(&bytes[UTF8_BOM.len()..]);
        let records = reader
            .records()
            .map(|r| r.expect("valid utf-8 csv"))
            .collect();
        (records, bytes)
    }

    #[test]
    fn writes_a_utf8_bom_before_the_header() {
        let (_, bytes) = export(&ScanResult::default());
        assert_eq!(&bytes[..3], UTF8_BOM);
        assert_eq!(&bytes[3..3 + HEADERS[0].len()], b"Group name");
    }

    #[test]
    fn writes_only_the_header_for_an_empty_result() {
        let (records, _) = export(&ScanResult::default());
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].iter().collect::<Vec<_>>(), HEADERS.to_vec());
    }

    #[test]
    fn writes_exact_groups_before_possible_groups() {
        let result = ScanResult {
            total_files: 4,
            skipped_items: 0,
            exact_groups: vec![group(
                "Rey Martin",
                vec![file("a.xlsx", "C:\\one", "2024-01-02T03:04:05Z", 10, true)],
                false,
            )],
            possible_groups: vec![group(
                "Reyes Martin",
                vec![file("b.docx", "C:\\two", "2024-01-02T03:04:05Z", 20, false)],
                true,
            )],
            unparsed: vec![],
        };

        let (records, _) = export(&result);
        assert_eq!(records.len(), 3);
        assert_eq!(&records[1][0], "Rey Martin");
        assert_eq!(&records[1][1], "exact");
        assert_eq!(&records[1][2], "normal");
        assert_eq!(&records[1][3], "a.xlsx");
        assert_eq!(&records[1][5], "Excel");
        assert_eq!(&records[1][6], "xlsx");
        assert_eq!(&records[1][7], "2024-01-02 03:04");
        assert_eq!(&records[1][8], "10");
        assert_eq!(&records[1][9], "yes");

        assert_eq!(&records[2][0], "Reyes Martin");
        assert_eq!(&records[2][1], "possible");
        assert_eq!(&records[2][2], "low");
        assert_eq!(&records[2][5], "Word");
        assert_eq!(&records[2][9], "no");
    }

    #[test]
    fn keeps_every_file_of_a_group_together() {
        let result = ScanResult {
            total_files: 5,
            skipped_items: 0,
            exact_groups: vec![
                group(
                    "Alvarez",
                    vec![
                        file("one.xlsx", "C:\\a", "2024-01-02T03:04:05Z", 1, false),
                        file("two.docx", "C:\\a", "2024-01-02T03:04:05Z", 2, false),
                    ],
                    false,
                ),
                group(
                    "Madonna",
                    vec![file("three.xlsx", "C:\\b", "2024-01-02T03:04:05Z", 3, true)],
                    false,
                ),
            ],
            possible_groups: vec![],
            unparsed: vec![],
        };

        let (records, _) = export(&result);
        assert_eq!(records.len(), 4);
        assert_eq!(&records[1][0], "Alvarez");
        assert_eq!(&records[2][0], "Alvarez");
        assert_eq!(&records[3][0], "Madonna");
    }

    #[test]
    fn quotes_names_containing_commas_quotes_and_newlines() {
        let awkward = "Rey, \"Martín\" \n Jr..xlsx";
        let result = ScanResult {
            total_files: 1,
            skipped_items: 0,
            exact_groups: vec![group(
                "Rey, Martin",
                vec![file(awkward, "C:\\a, b\\c", "2024-01-02T03:04:05Z", 7, true)],
                false,
            )],
            possible_groups: vec![],
            unparsed: vec![],
        };

        let (records, _) = export(&result);
        // A round trip through a real CSV parser is the assertion: the embedded
        // comma, quotes and newline all have to survive.
        assert_eq!(&records[1][3], awkward);
        assert_eq!(&records[1][4], "C:\\a, b\\c");
    }

    #[test]
    fn prefixes_text_cells_that_would_be_read_as_formulas() {
        let result = ScanResult {
            total_files: 1,
            skipped_items: 0,
            exact_groups: vec![group(
                "=SUM(A1)",
                vec![
                    file("=1+1.xlsx", "+invoice.docx", "2024-01-02T03:04:05Z", 1, false),
                    file("@cmd.docx", "C:\\safe", "2024-01-02T03:04:05Z", 1, false),
                ],
                false,
            )],
            possible_groups: vec![],
            unparsed: vec![],
        };

        let (records, _) = export(&result);
        assert_eq!(&records[1][0], "'=SUM(A1)");
        assert_eq!(&records[1][3], "'=1+1.xlsx");
        assert_eq!(&records[1][4], "'+invoice.docx");
        assert_eq!(&records[2][3], "'@cmd.docx");
        assert_eq!(&records[2][4], "C:\\safe");
    }

    #[test]
    fn converts_timestamps_to_the_requested_local_offset() {
        let iso = "2024-03-04T23:30:00Z";
        let plus_one = UtcOffset::from_hms(1, 0, 0).unwrap();
        assert_eq!(format_local(iso, UtcOffset::UTC), "2024-03-04 23:30");
        assert_eq!(format_local(iso, plus_one), "2024-03-05 00:30");
    }

    #[test]
    fn leaves_the_modified_cell_empty_for_an_unparseable_timestamp() {
        assert_eq!(format_local("", UtcOffset::UTC), "");
        assert_eq!(format_local("not a timestamp", UtcOffset::UTC), "");
    }

    #[test]
    fn accepts_a_result_serialised_the_way_the_ui_sends_it() {
        // The UI hands the whole result back over IPC, so the JSON shape has to
        // match the camelCase field names the TypeScript types use.
        let result = ScanResult {
            total_files: 2,
            skipped_items: 3,
            exact_groups: vec![group(
                "Rey Martin",
                vec![file("Rey, Martin.xlsx", "C:\\a", "2024-01-02T03:04:05Z", 10, true)],
                false,
            )],
            possible_groups: vec![],
            unparsed: vec![],
        };

        let json = serde_json::to_string(&result).unwrap();
        for field in [
            "\"exactGroups\"",
            "\"possibleGroups\"",
            "\"totalFiles\"",
            "\"skippedItems\"",
            "\"unparsed\"",
            "\"modifiedIso\"",
            "\"isNewest\"",
            "\"sizeBytes\"",
            "\"lowConfidence\"",
        ] {
            assert!(json.contains(field), "missing {field} in {json}");
        }

        let back: ScanResult = serde_json::from_str(&json).unwrap();
        assert_eq!(back, result);
    }

    #[test]
    fn reports_a_readable_error_when_the_path_cannot_be_written() {
        let result = ScanResult::default();
        let error = write_csv(&result, Path::new("Z:\\definitely\\missing\\out.csv"), UtcOffset::UTC)
            .expect_err("writing to a missing drive must fail");
        assert!(error.starts_with("could not write "), "got: {error}");
    }
}
