<#
.SYNOPSIS
Builds a Microsoft Store-ready MSIX package (unsigned for Partner Center upload, or
self-signed for local sideload testing) including compiled resources.pri and manifest verification.

.EXAMPLE
# Build unsigned MSIX for Microsoft Partner Center submission:
.\scripts\package-msix.ps1 -IdentityName "12345Publisher.Deskr" -Publisher "CN=YOUR-PARTNER-CENTER-GUID" -PublisherDisplayName "Your Name" -Version "1.0.2.0"

.EXAMPLE
# Build and self-sign a local test MSIX for sideloading via Add-AppxPackage:
.\scripts\package-msix.ps1 -SelfSign
#>
[CmdletBinding()]
param(
    [string]$IdentityName = "Deskr.DesktopSuite",
    [string]$Publisher = "CN=Deskr Contributors",
    [string]$PublisherDisplayName = "Deskr Contributors",
    [string]$Version = "1.0.2.0",
    [string]$OutDir = "",
    [switch]$SelfSign,
    [string]$PfxPath = "",
    [string]$PfxPassword = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $OutDir) {
    $OutDir = Join-Path $repoRoot 'dist'
} else {
    $OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
}
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

function Find-WinSdkTool([string]$ToolName) {
    $cmd = Get-Command $ToolName -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $kits = 'C:\Program Files (x86)\Windows Kits\10\bin'
    if (Test-Path -LiteralPath $kits) {
        $dirs = Get-ChildItem -LiteralPath $kits -Directory | Sort-Object Name -Descending
        foreach ($d in $dirs) {
            $cand = Join-Path $d.FullName "x64\$ToolName"
            if (Test-Path -LiteralPath $cand) { return $cand }
        }
    }
    throw "Required Windows 10/11 SDK tool '$ToolName' was not found. Install the Windows 11 SDK."
}

$makeAppx = Find-WinSdkTool 'makeappx.exe'
$makePri = Find-WinSdkTool 'makepri.exe'
$signTool = if ($SelfSign -or $PfxPath) { Find-WinSdkTool 'signtool.exe' } else { $null }

# 1. Ensure high-DPI MSIX asset set exists
$msixAssets = Join-Path $repoRoot 'packaging\msix\Assets'
if (-not (Test-Path -LiteralPath (Join-Path $msixAssets 'StoreLogo.png'))) {
    & (Join-Path $PSScriptRoot 'generate-msix-assets.ps1')
}

# 2. Build release binaries unless -SkipBuild
if (-not $SkipBuild) {
    Write-Output '[1/5] Building release binaries (deskr.exe, deskr-center.exe, deskr_xaml_styler.dll, deskr_shell_menu.dll)...'
    Push-Location $repoRoot
    try {
        & cargo build --release -p deskr --locked
        if ($LASTEXITCODE -ne 0) { throw 'cargo build --release -p deskr failed' }
        Push-Location (Join-Path $repoRoot 'apps\xaml-styler')
        try {
            & cargo build --release --lib --locked
            if ($LASTEXITCODE -ne 0) { throw 'cargo build deskr_xaml_styler.dll failed' }
        } finally { Pop-Location }
        Push-Location (Join-Path $repoRoot 'apps\shell-menu')
        try {
            & cargo build --release --lib --locked
            if ($LASTEXITCODE -ne 0) { throw 'cargo build deskr_shell_menu.dll failed' }
        } finally { Pop-Location }
        Push-Location (Join-Path $repoRoot 'apps\center-ui')
        try {
            & npm run build
            if ($LASTEXITCODE -ne 0) { throw 'frontend Vite build failed' }
        } finally { Pop-Location }
        & cargo build --release --manifest-path (Join-Path $repoRoot 'apps\center-ui\src-tauri\Cargo.toml')
        if ($LASTEXITCODE -ne 0) { throw 'cargo build deskr-center.exe failed' }
    } finally { Pop-Location }
}

$deskrExe = Join-Path $repoRoot 'target\release\deskr.exe'
$centerExe = Join-Path $repoRoot 'apps\center-ui\src-tauri\target\release\deskr-center.exe'
$xamlDll = Join-Path $repoRoot 'apps\xaml-styler\target\release\deskr_xaml_styler.dll'
$shellDll = Join-Path $repoRoot 'apps\shell-menu\target\release\deskr_shell_menu.dll'
foreach ($bin in @($deskrExe, $centerExe, $xamlDll, $shellDll)) {
    if (-not (Test-Path -LiteralPath $bin)) {
        throw "Missing required release binary: $bin (re-run without -SkipBuild)"
    }
}

# 3. Verify Store compliance: explicit asInvoker and zero requireAdministrator manifests
Write-Output '[2/5] Verifying Store compliance (strict asInvoker, zero UAC elevation, manifest integrity)...'
foreach ($exe in @($deskrExe, $centerExe)) {
    $raw = [System.IO.File]::ReadAllBytes($exe)
    $ascii = [System.Text.Encoding]::ASCII.GetString($raw)
    if ($ascii -match 'requireAdministrator|highestAvailable') {
        throw "Store policy violation: '$exe' requests elevated execution in its manifest!"
    }
    if ($ascii -notmatch 'level="asInvoker"') {
        throw "Manifest compliance error: '$exe' is missing explicit level=`"asInvoker`" trustInfo!"
    }
}

# 4. Stage MSIX package layout
Write-Output '[3/5] Staging MSIX package layout & generating resources.pri...'
$stageDir = Join-Path $env:TEMP ("deskr-msix-stage-" + $PID)
$priWorkDir = Join-Path $env:TEMP ("deskr-msix-pri-" + $PID)
if (Test-Path -LiteralPath $stageDir) { Remove-Item -LiteralPath $stageDir -Recurse -Force }
if (Test-Path -LiteralPath $priWorkDir) { Remove-Item -LiteralPath $priWorkDir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
New-Item -ItemType Directory -Force -Path $priWorkDir | Out-Null

try {
    Copy-Item -LiteralPath $deskrExe -Destination (Join-Path $stageDir 'deskr.exe')
    Copy-Item -LiteralPath $centerExe -Destination (Join-Path $stageDir 'deskr-center.exe')
    Copy-Item -LiteralPath $xamlDll -Destination (Join-Path $stageDir 'deskr_xaml_styler.dll')
    Copy-Item -LiteralPath $shellDll -Destination (Join-Path $stageDir 'deskr_shell_menu.dll')
    foreach ($doc in @('LICENSE-MIT', 'LICENSE-APACHE', 'README.md')) {
        Copy-Item -LiteralPath (Join-Path $repoRoot $doc) -Destination (Join-Path $stageDir $doc)
    }
    Copy-Item -LiteralPath (Join-Path $repoRoot 'locales') -Destination (Join-Path $stageDir 'locales') -Recurse
    Copy-Item -LiteralPath (Join-Path $repoRoot 'assets') -Destination (Join-Path $stageDir 'assets') -Recurse
    # Remove standalone sparse manifest inside full MSIX package to avoid duplicate AppxManifest confusion
    $sparseManifest = Join-Path $stageDir 'assets\shell_menu\AppxManifest.xml'
    if (Test-Path -LiteralPath $sparseManifest) { Remove-Item -LiteralPath $sparseManifest -Force }
    Copy-Item -LiteralPath $msixAssets -Destination (Join-Path $stageDir 'StoreAssets') -Recurse

    # Render AppxManifest.xml with requested Identity/Publisher/Version
    $manifestSrc = Join-Path $repoRoot 'packaging\msix\AppxManifest.xml'
    [xml]$xml = Get-Content -LiteralPath $manifestSrc -Raw -Encoding UTF8
    $xml.Package.Identity.Name = $IdentityName
    $xml.Package.Identity.Publisher = $Publisher
    $xml.Package.Identity.Version = $Version
    $xml.Package.Properties.PublisherDisplayName = $PublisherDisplayName
    $manifestOut = Join-Path $stageDir 'AppxManifest.xml'
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($manifestOut, $xml.OuterXml, $utf8NoBom)

    # Compile a single flat resources.pri outside $stageDir so priconfig.xml is never indexed
    $priConfig = Join-Path $priWorkDir 'priconfig.xml'
    $priOutTmp = Join-Path $priWorkDir 'resources.pri'
    & $makePri createconfig /cf $priConfig /dq en-US /pv 10.0.0 /o | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "makepri createconfig failed ($LASTEXITCODE)" }
    [xml]$priXml = Get-Content -LiteralPath $priConfig -Raw -Encoding UTF8
    $pkgNode = $priXml.resources.packaging
    if ($pkgNode) { $priXml.resources.RemoveChild($pkgNode) | Out-Null }
    [System.IO.File]::WriteAllText($priConfig, $priXml.OuterXml, $utf8NoBom)
    & $makePri new /pr $stageDir /cf $priConfig /mn $manifestOut /of $priOutTmp /o | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "makepri new failed ($LASTEXITCODE)" }
    Copy-Item -LiteralPath $priOutTmp -Destination (Join-Path $stageDir 'resources.pri') -Force

    # Verify required side-by-side layout BEFORE packing
    $requiredStageEntries = @(
        'deskr.exe',
        'deskr-center.exe',
        'deskr_xaml_styler.dll',
        'deskr_shell_menu.dll',
        'AppxManifest.xml',
        'resources.pri',
        'locales\en.toml',
        'locales\ar.toml',
        'assets\shell_styles\profiles.json'
    )
    foreach ($rel in $requiredStageEntries) {
        $full = Join-Path $stageDir $rel
        if (-not (Test-Path -LiteralPath $full -PathType Leaf)) {
            throw "MSIX staging incomplete: missing required package file '$rel'"
        }
    }

    # 5. Pack .msix via MakeAppx.exe
    $shortVer = ($Version.Split('.')[0..2] -join '.')
    $msixName = "deskr-$shortVer-windows-x64.msix"
    $msixOut = Join-Path $OutDir $msixName
    if (Test-Path -LiteralPath $msixOut) { Remove-Item -LiteralPath $msixOut -Force }
    Write-Output "[4/5] Packing & strictly validating MSIX via $makeAppx ..."
    & $makeAppx pack /d $stageDir /p $msixOut /o
    if ($LASTEXITCODE -ne 0) { throw "MakeAppx pack failed ($LASTEXITCODE)" }

    # Verify packaged .msix ZIP entries strictly enforce side-by-side binaries at package root
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [System.IO.Compression.ZipFile]::OpenRead($msixOut)
    try {
        $entryMap = @{}
        foreach ($e in $zip.Entries) {
            $norm = $e.FullName -replace '\\', '/'
            $entryMap[$norm.ToLowerInvariant()] = $e
        }
        $requiredArchiveEntries = @(
            'deskr.exe',
            'deskr-center.exe',
            'deskr_xaml_styler.dll',
            'deskr_shell_menu.dll',
            'appxmanifest.xml',
            'resources.pri',
            'locales/en.toml',
            'locales/ar.toml',
            'assets/shell_styles/profiles.json'
        )
        foreach ($req in $requiredArchiveEntries) {
            if (-not $entryMap.ContainsKey($req)) {
                throw "MSIX archive verification FAILED: missing required entry '$req' in $msixOut"
            }
            if ($entryMap[$req].Length -le 0) {
                throw "MSIX archive verification FAILED: entry '$req' is empty in $msixOut"
            }
        }
        Write-Output 'Verified side-by-side MSIX root binaries:'
        foreach ($binKey in @('deskr.exe', 'deskr-center.exe', 'deskr_xaml_styler.dll', 'deskr_shell_menu.dll')) {
            $item = $entryMap[$binKey]
            Write-Output ("  - {0} ({1} bytes)" -f $item.FullName, $item.Length)
        }
    } finally {
        $zip.Dispose()
    }

    # Optional signing for local sideload testing (Store Partner Center signs submission packages itself!)
    if ($PfxPath) {
        Write-Output "[5/5] Signing MSIX with provided PFX: $PfxPath ..."
        $signArgs = @('sign', '/fd', 'SHA256', '/f', $PfxPath)
        if ($PfxPassword) { $signArgs += @('/p', $PfxPassword) }
        $signArgs += $msixOut
        & $signTool @signArgs
        if ($LASTEXITCODE -ne 0) { throw "signtool failed ($LASTEXITCODE)" }
    } elseif ($SelfSign) {
        Write-Output "[5/5] Self-signing MSIX for local sideload verification ($Publisher)..."
        $cert = Get-ChildItem Cert:\CurrentUser\My | Where-Object {
            $_.Subject -eq $Publisher -and $_.HasPrivateKey -and $_.NotAfter -gt (Get-Date).AddDays(1)
        } | Select-Object -First 1
        if (-not $cert) {
            $cert = New-SelfSignedCertificate -Type Custom -Subject $Publisher `
                -KeyUsage DigitalSignature -FriendlyName 'Deskr Local MSIX Dev Signing' `
                -CertStoreLocation 'Cert:\CurrentUser\My' `
                -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
        }
        & $signTool sign /fd SHA256 /sha1 $cert.Thumbprint $msixOut
        if ($LASTEXITCODE -ne 0) { throw "signtool self-sign failed ($LASTEXITCODE)" }
        $cerOut = Join-Path $OutDir 'deskr-dev-test.cer'
        Export-Certificate -Cert $cert -FilePath $cerOut -Force | Out-Null
        Write-Output "Exported local test certificate: $cerOut (import to LocalMachine\TrustedPeople or CurrentUser\TrustedPeople to sideload)"
    } else {
        Write-Output '[5/5] Unsigned Store submission MSIX ready (Microsoft Partner Center signs Store builds automatically).'
    }

    $sizeMb = [Math]::Round((Get-Item -LiteralPath $msixOut).Length / 1MB, 2)
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $msixOut).Hash.ToLowerInvariant()
    Write-Output "SUCCESS: $msixOut ($sizeMb MB, SHA-256: $hash)"
} finally {
    if (Test-Path -LiteralPath $stageDir) { Remove-Item -LiteralPath $stageDir -Recurse -Force -ErrorAction SilentlyContinue }
    if (Test-Path -LiteralPath $priWorkDir) { Remove-Item -LiteralPath $priWorkDir -Recurse -Force -ErrorAction SilentlyContinue }
}
