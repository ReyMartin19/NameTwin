#requires -Version 5.1
<#
.SYNOPSIS
    Collects the NameTwin release artifacts into .\dist-release.

.DESCRIPTION
    Assumes the release build has already been made:
        node node_modules\@tauri-apps\cli\tauri.js build --bundles nsis

    Copies the NSIS installer, builds the portable zip (renamed executable plus
    README.txt) and writes SHA256SUMS.txt for both.

    Does not sign anything. See BUILD.md section 7 for signing hooks.
#>

[CmdletBinding()]
param(
    [string]$Version = '1.0.0',
    [string]$RepoRoot = (Split-Path -Parent $PSScriptRoot),
    [string]$OutDir = (Join-Path (Split-Path -Parent $PSScriptRoot) 'dist-release')
)

$ErrorActionPreference = 'Stop'

$bundleExe   = Join-Path $RepoRoot "src-tauri\target\release\bundle\nsis\NameTwin_${Version}_x64-setup.exe"
$releaseExe  = Join-Path $RepoRoot 'src-tauri\target\release\nametwin.exe'
$setupOut    = Join-Path $OutDir  "NameTwin-$Version-setup.exe"
$zipOut      = Join-Path $OutDir  "NameTwin-$Version-portable.zip"
$readmeSrc   = Join-Path $PSScriptRoot 'portable-README.txt'
$stageDir    = Join-Path $OutDir  'portable'

foreach ($p in @($bundleExe, $releaseExe, $readmeSrc)) {
    if (-not (Test-Path -LiteralPath $p)) { throw "missing input: $p" }
}

# a running app would block these operations
$running = Get-Process nametwin -ErrorAction SilentlyContinue
if ($running) {
    Write-Warning "nametwin.exe is running (pid $($running.Id -join ',')); it will be stopped."
    $running | Stop-Process -Force
    Start-Sleep -Seconds 2
}

New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
if (Test-Path -LiteralPath $stageDir) { Remove-Item -LiteralPath $stageDir -Recurse -Force }
New-Item -ItemType Directory -Path $stageDir -Force | Out-Null

Write-Host "installer : $bundleExe"
Copy-Item -LiteralPath $bundleExe -Destination $setupOut -Force

Write-Host "portable  : $releaseExe -> NameTwin.exe"
Copy-Item -LiteralPath $releaseExe -Destination (Join-Path $stageDir 'NameTwin.exe') -Force
Copy-Item -LiteralPath $readmeSrc   -Destination (Join-Path $stageDir 'README.txt')  -Force

if (Test-Path -LiteralPath $zipOut) { Remove-Item -LiteralPath $zipOut -Force }
Compress-Archive -Path (Join-Path $stageDir 'NameTwin.exe'), (Join-Path $stageDir 'README.txt') `
    -DestinationPath $zipOut -CompressionLevel Optimal

# --- hashes ---------------------------------------------------------------
$sumsPath = Join-Path $OutDir 'SHA256SUMS.txt'
$lines = foreach ($f in @($setupOut, $zipOut)) {
    $h = (Get-FileHash -LiteralPath $f -Algorithm SHA256).Hash.ToLowerInvariant()
    "$h  $(Split-Path -Leaf $f)"
}
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($sumsPath, ($lines -join "`n") + "`n", $utf8NoBom)

# --- report ---------------------------------------------------------------
Write-Host ''
Write-Host '=== dist-release ==='
Get-ChildItem -LiteralPath $OutDir -File | Sort-Object Name | ForEach-Object {
    $rel = if ($_.DirectoryName -eq $OutDir) { $_.Name } else { $_.FullName }
    [pscustomobject]@{
        File = $rel
        Bytes = $_.Length
        MiB = [math]::Round($_.Length / 1MB, 2)
    }
} | Format-Table -AutoSize | Out-String | Write-Host

Write-Host '=== SHA256SUMS.txt ==='
Get-Content -LiteralPath $sumsPath | ForEach-Object { Write-Host "  $_" }

Write-Host "output folder: $OutDir"
