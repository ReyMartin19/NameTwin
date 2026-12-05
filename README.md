# NameTwin

A read-only Windows 11 desktop tool for finding duplicate employee service-record files, even when the names are written in a different order.
For example, `Rey, Martin.xlsx` in one folder and `Martin Rey - Service Record (1).doc` in another are recognized as the same person.

Built with Tauri 2, Vue 3 and TypeScript, with a Rust backend for fast scanning.

> NameTwin only reads file names and dates. It never opens, changes, moves, renames or deletes your files.

## Why

Existing duplicate finders compare exact file names or file contents, so they miss names like `rey, martin` and `martin rey`.
NameTwin normalizes each name (word order, punctuation, noise words, capitalization, accents) and groups files that belong to the same person.
Comparing the contents of the duplicates, and deciding which record to keep, is left to you.

## Features

### Find duplicates
Scan one or more folders (including subfolders) and see every group of files that share the same person name.
- Each group lists the files with their folder, type, modified date and size.
- The newest file in a group is badged "Newest". If several files share the top date, they are badged "Same date" instead.

### Check new batch
Compare a new batch of files against an already-cleaned **main** folder.
- **Matches in main:** batch files whose name matches files in main, with a "Newer in batch" badge when a batch file is strictly newer than every main file.
- **Possible matches:** near-matches found by optional fuzzy matching.
- **Not in main:** people who are not in your main folder yet (duplicates inside the batch are grouped together).
- The main folder is remembered between launches. A batch folder cannot be the main folder, inside it, or contain it.

### Shared tools
- **Fuzzy matching** (off by default): finds near-matches such as one-letter typos and lists them separately as possible matches. It never chains one near-match through another.
- **Noise words:** an editable list of words ignored when comparing names.
- **Search, type filter (Excel/Word), sort**, and **Export to CSV** (everything, UTF-8 with BOM so Excel opens it correctly).
- Open file, Show in folder and Copy path on every row.
- Light, dark and system themes.

## How names are matched

For every file, NameTwin builds a name key:
1. Takes the file name without its extension, removes accents and lowercases it.
2. Removes copy markers such as `(1)`, `- copy` and `copy of`.
3. Replaces punctuation with spaces and splits the name into words.
4. Drops noise words, numbers (including years), single-letter initials, version tokens such as `v2`, and suffixes (`Jr`, `Sr`, `II`, `III`, `IV`).
5. Sorts the remaining words alphabetically.

So `Rey, Martin`, `martin_rey`, `REY A. MARTIN Jr.` and `Martin Rey - Service Record (1)` all give the key `martin rey`.
Files with the same key are grouped together, whatever folder they are in. A single-word key is marked "low confidence".

Default noise words: service, record, records, sr, scan, scans, scanned, copy, final, updated, latest, new, old, file, form, employee, emp.

## Supported files

Excel: `.xlsx .xls .xlsm .xlsb .xltx .xltm .csv`
Word: `.docx .doc .docm .dotx .rtf`

Other file types are ignored without a message. Office lock files (`~$...`), hidden and system files and the Recycle Bin are skipped.

## Install

Use the packaged files from `dist-release`:
- `NameTwin-<version>-setup.exe` installs for the current user only and needs no administrator rights.
- `NameTwin-<version>-portable.zip` contains `NameTwin.exe`, which runs from any folder without installing.

The builds are **not code-signed**. If Windows Smart App Control is On, it can block unsigned apps with no override.
SmartScreen may show a warning that you can bypass through "More info".

## Settings

Saved as `settings.json` in `%APPDATA%\com.nametwin.desktop\` (the folder list, noise words, fuzzy switch, theme and main folder).
Uninstalling keeps your settings.

## Develop

Requirements: Windows 11, Node.js, the Rust toolchain with the MSVC build tools, and WebView2 (included with Windows 11).

```
npm install
npm run tauri dev
```

Run the tests:

```
npm test
cd src-tauri
cargo test
```

Build the installer and the portable app:

```
npm run tauri build
```

Output: `src-tauri\target\release\bundle\nsis\`. See `BUILD.md` for the full release steps, signing hooks and known problems.
