# Building NameTwin 1.0.0 (Windows)

Read-only duplicate-name and batch-check tool for Excel and Word files.
NameTwin never renames, moves, copies or deletes anything.

---

## 1. Prerequisites

| Requirement | Notes |
| --- | --- |
| Windows 11 (or Windows 10 1803+) x64 | Build host and target |
| Rust | `rustup` stable, `cargo --version` must work |
| Node.js | v20+ (built and tested on v24.19.0) |
| Visual Studio Build Tools | "Desktop development with C++" workload — needed by the WebView2/WRY native build |
| Windows SDK | Included in the C++ workload |
| NSIS | Downloaded automatically by the Tauri CLI on first bundle (into its own cache). No manual install. |

Tauri toolchain versions used for this release:

- `tauri-cli 2.12.0` (local `devDependency`, so `npm ci` pins it)
- `tauri 2.12.0` (Rust crate)
- `rust-version = "1.77"` in `src-tauri/Cargo.toml`

## 2. Build from scratch

Run every command from the repository root (`C:\Users\Rey\Projects\nametwin`).

```powershell
# 1. dependencies
npm ci

# 2. frontend type-check + build (this is what Tauri embeds)
npm run build

# 3. release build + NSIS installer (runs step 2 again via beforeBuildCommand)
node node_modules\@tauri-apps\cli\tauri.js build --bundles nsis
```

Use the `node ...\tauri.js` form on purpose. `npx tauri` and `npx --no-install tauri`
both hang in this environment; the local CLI is already a project dependency, so
there is nothing to fetch.

### Outputs

| Artifact | Path |
| --- | --- |
| Release executable | `src-tauri\target\release\nametwin.exe` |
| NSIS installer | `src-tauri\target\release\bundle\nsis\NameTwin_1.0.0_x64-setup.exe` |
| Curated release set | `dist-release\` (see section 8) |

### Release profile

`src-tauri\Cargo.toml`:

```toml
[profile.release]
opt-level = 3
lto = true
codegen-units = 1
strip = true
# panic = "abort" is deliberately NOT set
```

`panic = "abort"` was removed from the template default because it breaks
`cargo test --release` (the test harness cannot catch panics) and it changes
runtime behaviour: with it, a panic aborts the process immediately instead of
unwinding. Nothing in this app depends on abort-on-panic, so leaving it off
keeps release behaviour identical to debug and keeps the test suite runnable.

Debug profile is untouched.

## 3. Tests and lints

```powershell
# lints (all targets)
cargo clippy --all-targets --message-format short

# unit + integration tests
cargo test

# frontend tests
npm test
```

### Release performance tests (ignored by default)

The two `*_perf` tests are marked `#[ignore]` because they are slow. Run them
in release mode:

```powershell
# 50,000-file main folder + 5,000-file batch folder, fuzzy on (its own default)
cargo test --release --test batch_perf -- --ignored --nocapture --test-threads 1

# 50,000 files in 200 folders; fuzziness is opt-in via the env var
$env:NAMETWIN_PERF_FUZZY = "1"
cargo test --release --test scan_perf -- --ignored --nocapture --test-threads 1
```

## 4. Bumping the version

Five places must agree. Cargo and the Tauri config must match or the build
fails/embeds the wrong version in the installer.

1. `package.json` → `"version"`
2. `src-tauri\Cargo.toml` → `[package] version`
3. `src-tauri\tauri.conf.json` → `"version"`
4. `src-tauri\Cargo.lock` → the `nametwin` entry (Cargo updates it automatically
   on the next build; run `cargo check` and confirm the diff)
5. `dist-release\` → the new artifact filenames, and regenerate
   `SHA256SUMS.txt`

The portable `README.txt` also carries the version number
(`dist-release\portable\README.txt`, first line).

After bumping, re-run the full build (section 2) and the packaging script
(section 8).

## 5. Installer behaviour

- Bundle type: **NSIS only**. MSI is not produced
  (`bundle.targets = ["nsis"]`).
- Scope: **per user** (`bundle.windows.nsis.installMode = "currentUser"`).
  The installer declares `RequestExecutionLevel user`, so it **never asks for
  administrator rights**, and installs to
  `%LOCALAPPDATA%\NameTwin` (typically
  `C:\Users\<you>\AppData\Local\NameTwin`).
- **Start Menu shortcut**: always created at
  `%APPDATA%\Microsoft\Windows\Start Menu\Programs\NameTwin.lnk`.
- **Desktop shortcut**: *optional*. On the interactive installer's Finish page
  the standard "Show readme" checkbox is retitled **"Create desktop
  shortcut"** and is **unchecked by default**. Leave it unticked for no
  desktop shortcut.
  Note: a **silent** install (`setup.exe /S`) cannot prompt, so it creates the
  desktop shortcut automatically. This is Tauri template behaviour, not
  something this app configures.
- **WebView2**: default handling (`webviewInstallMode` is left unset, which
  resolves to `downloadBootstrapper`). On Windows 11 the runtime is already
  present, so the installer normally does nothing for WebView2. The full
  offline runtime is deliberately **not** bundled, which keeps the installer
  at ~2.1 MiB.
- **Uninstall**: removes the executable, `uninstall.exe`, the Start Menu
  shortcut, the desktop shortcut (if created) and the Add/Remove Programs
  registry entry.
- **Settings survive uninstall.** The uninstaller shows a **"Delete app
  data"** checkbox that is **unchecked by default**; only ticking it removes
  the settings folder. A silent uninstall never ticks it.

## 6. Where settings live

```
%APPDATA%\com.nametwin.desktop\settings.json
```

typically `C:\Users\<you>\AppData\Roaming\com.nametwin.desktop\settings.json`

The directory name is the Tauri **bundle identifier** (`com.nametwin.desktop`
in `src-tauri\tauri.conf.json`). A single UTF-8 JSON file holds the scan
folders, noise words, fuzzy toggle, theme and remembered main folder.

Both the installed app and the portable `NameTwin.exe` use this same path,
because the identifier is compiled into the executable. They therefore share
settings.

> **Changing the identifier moves this folder.** The identifier was
> `com.rey.nametwin` during development; its settings file
> (`%APPDATA%\com.rey.nametwin\settings.json`) is still on disk and is no
> longer read. Copy it across by hand if you want the old settings back.

> **Do not hand-edit `settings.json` with an editor that writes a UTF-8 BOM**
> (Notepad's default "UTF-8" save is BOM-less on Windows 11, but many other
> editors are not). A leading BOM makes the JSON parser fail and NameTwin
> silently falls back to defaults, discarding your preferences. The file the
> app writes itself never contains a BOM.

## 7. Signing (optional, not used for this release)

This release is **unsigned**. Self-signed certificates were deliberately not
created: they do not satisfy Smart App Control, which requires a certificate
from a trusted CA with a positive reputation.

To sign later, set a Tauri `signCommand` in `src-tauri\tauri.conf.json`:

```jsonc
"bundle": {
  "windows": {
    "signCommand": "%TAURI_SIGN_COMMAND%"
  }
}
```

Tauri substitutes the placeholders and runs the command, so no rebuild of the
config is needed. Set the environment variable before building:

```powershell
# from Azure Key Vault / Trusted Signing
$env:TAURI_SIGNING_TIMESTAMP_URL = "http://timestamp.digicert.com"
$env:TAURI_SIGNING_TIMESTAMP_DIGITAL_SIGNATURE = "<base64 cert>"
$env:TAURI_SIGNING_DIGEST_ALGORITHM = "sha256"
$env:TAURI_SIGNING_SIGNATURE = "<base64 signature>"

# self-managed key on a build agent, or a local PFX for testing
$env:TAURI_SIGN_COMMAND = 'signtool sign /sha1 %TAURI_SIGNING_CERTIFICATE_THUMBPRINT% /fd %TAURI_SIGNING_DIGEST_ALGORITHM% /tr %TAURI_SIGNING_TIMESTAMP_URL% /td %TAURI_SIGNING_TIMESTAMP_DIGEST_ALGORITHM% /d "%TAURI_SIGNING_TIMESTAMP_DIGITAL_SIGNATURE%" %TAURI_SIGNING_SIGNATURE% %1'

# The full "1.0.0" value is substituted here:
$env:TAURI_SIGN_COMMAND = $env:TAURI_SIGN_COMMAND -replace '<base64 signature>', $env:TAURI_SIGNING_SIGNATURE
```

Verify afterwards with:

```powershell
Get-AuthenticodeSignature .\NameTwin-1.0.0-setup.exe | Format-List
```

## 8. Producing the `dist-release` folder

Run after the build in section 2:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\package-release.ps1
```

This copies the installer, builds the portable zip, writes `SHA256SUMS.txt`
and prints the sizes and hashes.

## 9. Gotchas hit while building this

- **Stale frontend in the binary.** Tauri embeds `dist\` at compile time. If
  `src-tauri\tauri.conf.json` or `Cargo.toml` changes, Cargo may not rebuild,
  so a stale `dist` silently ships. Fix:
  `cargo clean -p nametwin` and rebuild.
- **A running `nametwin.exe` blocks the build** with
  `Access is denied` / `file is open by another process`, because the linker
  cannot replace the target. Always close the app first:
  `Get-Process nametwin | Stop-Process -Force`.
  A process copied to a *different* file name (for example
  `NameTwin-motw.exe`) shows up under that new name, so a
  `Get-Process nametwin` cleanup will miss it.
- **Cargo output filename collision.** The template has both a `nametwin` bin
  and a `nametwin_lib` lib target sharing `src-tauri\src\main.rs`. Cargo
  prints harmless warnings about `nametwin_lib.lib` / `.dll` / `.dll.lib`.
  It is a known Windows template quirk (rust-lang/cargo#8519); left as is.
- **`npx tauri` hangs.** Use
  `node node_modules\@tauri-apps\cli\tauri.js` instead.
- **`panic = "abort"` breaks `cargo test --release`** — see section 2.
- **The native folder picker needs the app window focused.** A folder dialog
  that does not appear is almost always an unfocused parent window rather than
  a broken build.
- **A `.txt`, `.pdf` or `.jpg` file is invisible to NameTwin.** Only these
  extensions are scanned, and everything else is ignored *silently* (it is not
  even counted as "skipped"):

  | Kind | Extensions |
  | --- | --- |
  | Excel | `xlsx` `xls` `xlsm` `xlsb` `xltx` `xltm` `csv` |
  | Word | `docx` `doc` `docm` `dotx` `rtf` |

  Names beginning with `~` or `~$` (Office lock files) and `Thumbs.db`,
  `desktop.ini`, `.DS_Store` are also skipped. If a folder reports fewer files
  than you expect, check the extensions first.

## 10. Verifying a build by hand

```powershell
# hashes match the shipped SHA256SUMS.txt
Get-FileHash .\NameTwin-1.0.0-setup.exe -Algorithm SHA256
Get-FileHash .\NameTwin-1.0.0-portable.zip -Algorithm SHA256

# installer
.\NameTwin-1.0.0-setup.exe
#   -> installs to %LOCALAPPDATA%\NameTwin, no admin prompt
#   -> Finish page: tick "Create desktop shortcut" only if you want it
#   -> Start menu -> NameTwin, run a scan, confirm results
# Settings -> Settings -> Apps -> NameTwin -> Uninstall
#   -> tick nothing; the "Delete app data" box must stay UNCHECKED

# portable
.\NameTwin-1.0.0-portable.zip -> extract anywhere -> NameTwin.exe
```

Confirm after uninstall that `%LOCALAPPDATA%\NameTwin` is gone, both shortcuts
are gone, and `%APPDATA%\com.nametwin.desktop\settings.json` still exists.
