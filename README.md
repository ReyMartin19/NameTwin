# NameTwin

A Windows 11 desktop tool for keeping file names clean and consistent. It can:
- **Find duplicates:** files that share the same name, even when the words are in a different order or the name is written differently.
- **Check a new batch** of files against a folder you've already cleaned.
- **Rename files in bulk** with simple rules, with a preview first and an undo.

Built with Tauri 2, Vue 3 and TypeScript, with a Rust backend for fast scanning and safe renaming.

> **Duplicates** and **Batch** only read file names and dates. They never open, change, move, rename or delete your files.
> **Rename** is the only part that changes anything, and it only changes file names. It shows a preview first, never overwrites a file, and every batch can be undone.

## Features

### Duplicates
Scan one or more folders (including subfolders) and see every group of files that share a name.
- Each group lists its files with folder, type, modified date and size.
- The newest file in a group is marked "Newest". If several files share the latest date, they are marked "Same date" instead.

### Batch
Compare a new batch of files against a **main** folder.
- **Matches in main:** batch files whose name already exists in main, with a "Newer in batch" badge when a batch file is more recent.
- **Possible matches:** near-matches found by optional fuzzy matching.
- **Not in main:** files that have no match in main yet.
- The main folder is remembered between launches. A batch folder cannot be the main folder, inside it, or contain it.

### Rename
Pick folders, switch on the rules you want, check the preview, then apply. Rules run in order, and each one can be switched on or off.

- **Change case:** Title Case, UPPERCASE, lowercase or Sentence case, with a list of words to keep as written.
- **Add text:** add text at the start or end of the name.
- **Find and replace:** replace or remove text in the name.
- **Remove junk:** remove copy markers such as `(1)` or `- Copy` and words from your own list.
- **Tidy:** fix extra spaces, underscores and spacing around commas.
- **Name order:** switch between `Last, First` and `First Last`.
- **Extension case:** optionally make extensions lowercase.

Safety:
- Every file shows its old name, new name and status before anything changes.
- Existing files are never overwritten, and conflicts or invalid names are never applied.
- Files that can't be renamed (for example, because they are open in another program) are reported, and the rest are still renamed.
- Every batch is recorded, can be undone, and is recovered if the app stops in the middle.
- Only file names change: never the contents, the folders, or where a file is.

### Shared tools
- **Fuzzy matching** (off by default): finds near-matches such as one-letter typos and shows them separately.
- **Noise words:** an editable list of words ignored when comparing names.
- Search, type filter, sorting and **Export to CSV**.
- Open file, Show in folder and Copy path on every file.
- Light, dark and system themes.

## Supported files

Excel: `.xlsx .xls .xlsm .xlsb .xltx .xltm .csv`
Word: `.docx .doc .docm .dotx .rtf`

Other file types, hidden and system files, and temporary Office lock files (`~$...`) are ignored.

## Install

Use the packaged files from `dist-release`:
- `NameTwin-<version>-setup.exe` installs for the current user and needs no administrator rights.
- `NameTwin-<version>-portable.zip` contains `NameTwin.exe`, which runs from any folder without installing.
