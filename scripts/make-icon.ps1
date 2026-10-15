<#
.SYNOPSIS
    Draws the NameTwin source icon (1024x1024 PNG) and regenerates every
    platform icon from it.

.DESCRIPTION
    NameTwin groups files that have the same name, so the mark is two
    overlapping rounded "sheets" - one original, one its twin - on a blue
    rounded square. Two shapes is deliberate: it is the most that stays
    readable at 16x16 in the taskbar and Explorer, where a busier mark turns
    into a smudge.

    The 1024px source is written to src-tauri/icons/source-icon.png, then
    `tauri icon` derives 32/128/128@2x PNGs, the Windows Square*Logo set, a
    multi-size icon.ico and icon.icns from it.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\make-icon.ps1
#>
[CmdletBinding()]
param(
    # Left empty on purpose: $PSScriptRoot is not yet bound while parameter
    # defaults are evaluated, so the fallback below does the work.
    [string]$ProjectRoot = ''
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

if (-not $ProjectRoot) { $ProjectRoot = Split-Path -Parent $PSScriptRoot }

$iconDir = Join-Path $ProjectRoot 'src-tauri\icons'
if (-not (Test-Path -LiteralPath $iconDir)) {
    New-Item -ItemType Directory -Path $iconDir -Force | Out-Null
}
$sourcePath = Join-Path $iconDir 'source-icon.png'

# ---- palette (matches the app accent, see src/style.css) ----
$topColor    = [System.Drawing.Color]::FromArgb(255, 59, 130, 246)   # #3b82f6
$bottomColor = [System.Drawing.Color]::FromArgb(255, 23, 63, 138)    # #173f8a
$cardColor   = [System.Drawing.Color]::FromArgb(255, 255, 255, 255)
$lineColor   = [System.Drawing.Color]::FromArgb(140, 37, 99, 235)    # #2563eb

$S = 1024
$bmp = New-Object System.Drawing.Bitmap $S, $S
$g   = [System.Drawing.Graphics]::FromImage($bmp)

$g.SmoothingMode     = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
$g.PixelOffsetMode   = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
$g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
$g.Clear([System.Drawing.Color]::Transparent)

function New-Path([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

# ---- background: rounded square with a vertical gradient ----
$bgPath = New-Path 32 32 ($S - 64) ($S - 64) 200
$bgBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush `
    ([System.Drawing.Point]::new(0, 0)), ([System.Drawing.Point]::new(0, $S)),
    $topColor, $bottomColor
$g.FillPath($bgBrush, $bgPath)

# ---- the two sheets ----
# Back sheet is slightly transparent so the overlap reads as depth, and sits
# down-right of the front one.
$shadowOffset = 26
$back = New-Path 232 268 430 546 64
$g.FillPath([System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(90, 255, 255, 255)), (New-Path (232 + $shadowOffset) (268 + $shadowOffset) 430 546 64))

$front = New-Path 362 210 430 546 64
$g.FillPath([System.Drawing.SolidBrush]::new($cardColor), $front)

# ---- text lines on the front sheet ----
# Three bars, decreasing width, so it reads as a document without any glyph.
$pen = New-Object System.Drawing.Pen $lineColor, 34
$pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
$pen.EndCap   = [System.Drawing.Drawing2D.LineCap]::Round
foreach ($line in @(@(430, 300, 296), @(430, 400, 296), @(430, 500, 180))) {
    $g.DrawLine($pen, $line[0], $line[1], $line[0] + $line[2], $line[1])
}
# The last bar doubles as the "match" tick on the twin sheet behind it.
$g.DrawLine($pen, 330, 604, 372, 646)
$g.DrawLine($pen, 372, 646, 452, 566)

$g.Dispose()

$bmp.Save($sourcePath, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Host "wrote $sourcePath"

# ---- derive every platform icon from the source ----
$cli = Join-Path $ProjectRoot 'node_modules\@tauri-apps\cli\tauri.js'
if (-not (Test-Path -LiteralPath $cli)) {
    throw "Tauri CLI not found at $cli - run 'npm install' first."
}
Push-Location $ProjectRoot
try {
    & node $cli icon $sourcePath
    if ($LASTEXITCODE -ne 0) { throw "tauri icon failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}

Write-Host ''
Write-Host 'generated:'
Get-ChildItem -LiteralPath $iconDir -File |
    Sort-Object Name |
    ForEach-Object { '  {0,-24} {1,8:N0} bytes' -f $_.Name, $_.Length }
