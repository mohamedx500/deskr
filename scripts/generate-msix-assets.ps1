<#
.SYNOPSIS
Generates the complete high-DPI Microsoft Store MSIX icon, tile, taskbar targetsize,
unplated, and splash screen asset set under packaging\msix\Assets from the official Deskr icon.
#>
[CmdletBinding()]
param(
    [string]$SourceIcon = "",
    [string]$OutDir = ""
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $SourceIcon) { $SourceIcon = Join-Path $repoRoot 'apps\center-ui\src-tauri\icons\icon.png' }
if (-not $OutDir) { $OutDir = Join-Path $repoRoot 'packaging\msix\Assets' }

if (-not (Test-Path -LiteralPath $SourceIcon)) {
    throw "Source icon not found: $SourceIcon"
}

Add-Type -AssemblyName System.Drawing
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$srcImg = [System.Drawing.Image]::FromFile((Resolve-Path -LiteralPath $SourceIcon).Path)

function Save-AssetPng {
    param(
        [string]$FileName,
        [int]$Width,
        [int]$Height,
        [double]$IconScale = 0.72,
        [string]$BgHex = ""
    )
    $bmp = New-Object System.Drawing.Bitmap($Width, $Height, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    try {
        $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
        $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
        if ($BgHex) {
            $bg = [System.Drawing.ColorTranslator]::FromHtml($BgHex)
            $g.Clear($bg)
        } else {
            $g.Clear([System.Drawing.Color]::Transparent)
        }
        $minDim = [Math]::Min($Width, $Height)
        $drawSize = [int][Math]::Round($minDim * $IconScale)
        if ($drawSize -lt 12) { $drawSize = $minDim }
        $x = [int][Math]::Floor(($Width - $drawSize) / 2.0)
        $y = [int][Math]::Floor(($Height - $drawSize) / 2.0)
        $g.DrawImage($srcImg, $x, $y, $drawSize, $drawSize)
        $dest = Join-Path $OutDir $FileName
        $bmp.Save($dest, [System.Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $g.Dispose()
        $bmp.Dispose()
    }
}

try {
    # Store Logo (50x50 base + DPI scales)
    Save-AssetPng 'StoreLogo.png' 50 50 0.84
    Save-AssetPng 'StoreLogo.scale-100.png' 50 50 0.84
    Save-AssetPng 'StoreLogo.scale-125.png' 63 63 0.84
    Save-AssetPng 'StoreLogo.scale-150.png' 75 75 0.84
    Save-AssetPng 'StoreLogo.scale-200.png' 100 100 0.84
    Save-AssetPng 'StoreLogo.scale-400.png' 200 200 0.84

    # App List / Taskbar / Task Manager icon (44x44 base + scales + targetsize + unplated)
    Save-AssetPng 'Square44x44Logo.png' 44 44 0.86
    Save-AssetPng 'Square44x44Logo.scale-100.png' 44 44 0.86
    Save-AssetPng 'Square44x44Logo.scale-125.png' 55 55 0.86
    Save-AssetPng 'Square44x44Logo.scale-150.png' 66 66 0.86
    Save-AssetPng 'Square44x44Logo.scale-200.png' 88 88 0.86
    Save-AssetPng 'Square44x44Logo.scale-400.png' 176 176 0.86

    foreach ($sz in @(16, 24, 32, 48, 256)) {
        Save-AssetPng "Square44x44Logo.targetsize-$sz.png" $sz $sz 0.90
        Save-AssetPng "Square44x44Logo.altform-unplated_targetsize-$sz.png" $sz $sz 0.90
        Save-AssetPng "Square44x44Logo.altform-lightunplated_targetsize-$sz.png" $sz $sz 0.90
    }

    # Small Tile (71x71 base)
    Save-AssetPng 'SmallTile.png' 71 71 0.68
    Save-AssetPng 'SmallTile.scale-100.png' 71 71 0.68
    Save-AssetPng 'SmallTile.scale-200.png' 142 142 0.68

    # Medium Tile (150x150 base)
    Save-AssetPng 'Square150x150Logo.png' 150 150 0.56
    Save-AssetPng 'Square150x150Logo.scale-100.png' 150 150 0.56
    Save-AssetPng 'Square150x150Logo.scale-200.png' 300 300 0.56

    # Wide Tile (310x150 base)
    Save-AssetPng 'Wide310x150Logo.png' 310 150 0.58
    Save-AssetPng 'Wide310x150Logo.scale-100.png' 310 150 0.58
    Save-AssetPng 'Wide310x150Logo.scale-200.png' 620 300 0.58

    # Large Tile (310x310 base)
    Save-AssetPng 'Square310x310Logo.png' 310 310 0.48
    Save-AssetPng 'Square310x310Logo.scale-100.png' 310 310 0.48
    Save-AssetPng 'Square310x310Logo.scale-200.png' 620 620 0.48

    # Splash Screen (620x300 base)
    Save-AssetPng 'SplashScreen.png' 620 300 0.46 '#050508'
    Save-AssetPng 'SplashScreen.scale-100.png' 620 300 0.46 '#050508'
    Save-AssetPng 'SplashScreen.scale-200.png' 1240 600 0.46 '#050508'

    $count = (Get-ChildItem -LiteralPath $OutDir -Filter '*.png').Count
    Write-Output "Generated $count Microsoft Store MSIX assets in $OutDir"
} finally {
    $srcImg.Dispose()
}
