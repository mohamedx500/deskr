$ErrorActionPreference = 'Stop'
$targetVersion = '__VERSION__'
$artifact = '__ARTIFACT__'
$installDir = '__INSTALL_DIR__'
$cleanupDir = '__CLEANUP_DIR__'
$logPath = '__LOG_PATH__'
$waitPid = __WAIT_PID__
$kind = '__KIND__'
$isPortable = __IS_PORTABLE__
$relaunchCenter = __RELAUNCH_CENTER__
$skipRelaunch = __SKIP_RELAUNCH__
$selfScript = $MyInvocation.MyCommand.Path
$workDir = Join-Path $env:TEMP ("deskr-update-work-" + $PID)
$backupDir = Join-Path $workDir 'backup'
$extractDir = Join-Path $workDir 'extract'
$deskrExe = Join-Path $installDir 'deskr.exe'
$centerExe = Join-Path $installDir 'deskr-center.exe'
$updateSucceeded = $false

if (-not $logPath) {
    $baseLog = if ($isPortable) { Join-Path $installDir 'data\logs' } else { Join-Path $env:LOCALAPPDATA 'deskr\logs' }
    $logPath = Join-Path $baseLog 'updater.log'
}

function Write-Log([string]$msg) {
    try {
        $dir = Split-Path -Parent $logPath
        if ($dir -and (-not (Test-Path -LiteralPath $dir))) {
            New-Item -ItemType Directory -Force -Path $dir | Out-Null
        }
        $ts = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ss.fffZ')
        $line = "[$ts] [pid=$PID] $msg`r`n"
        [System.IO.File]::AppendAllText($logPath, $line, [System.Text.UTF8Encoding]::new($false))
    } catch {}
}

function Get-BinaryVersion([string]$path) {
    if (-not (Test-Path -LiteralPath $path)) { return 'missing' }
    try {
        $vi = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($path)
        if ($vi.FileVersion) { return $vi.FileVersion.Trim() }
        if ($vi.ProductVersion) { return $vi.ProductVersion.Trim() }
        return 'unversioned'
    } catch {
        return 'unknown'
    }
}

function Get-InstalledProcesses([string]$normDir) {
    $list = @()
    foreach ($proc in (Get-Process -Name 'deskr','deskr-center' -ErrorAction SilentlyContinue)) {
        try {
            if ($proc.Path -and (Split-Path -Parent $proc.Path).TrimEnd('\').ToLowerInvariant() -eq $normDir) {
                $list += $proc
            }
        } catch {}
    }
    return $list
}

function Wait-ParentExit {
    if ($waitPid -le 0) { return }
    Write-Log "Waiting for parent PID=$waitPid to exit..."
    $deadline = (Get-Date).AddSeconds(15)
    $exited = $false
    while ((Get-Date) -lt $deadline) {
        if (-not (Get-Process -Id $waitPid -ErrorAction SilentlyContinue)) {
            $exited = $true
            break
        }
        Start-Sleep -Milliseconds 120
    }
    if (-not $exited) {
        Write-Log "Parent PID=$waitPid still alive after 15s; forcing termination."
        Stop-Process -Id $waitPid -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 300
    } else {
        Write-Log "Parent PID=$waitPid exited cleanly."
    }

    # Wait briefly for any WebView2 child processes spawned by the exiting parent to release profile locks.
    $wvDeadline = (Get-Date).AddSeconds(4)
    while ((Get-Date) -lt $wvDeadline) {
        try {
            $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $waitPid AND Name = 'msedgewebview2.exe'" -ErrorAction SilentlyContinue)
            if ($children.Count -eq 0) { break }
        } catch {
            break
        }
        Start-Sleep -Milliseconds 150
    }
}

function Stop-InstalledDeskr {
    Wait-ParentExit
    $normDir = $installDir.TrimEnd('\').ToLowerInvariant()
    $running = @(Get-InstalledProcesses $normDir)
    if ($running.Count -gt 0 -and (Test-Path -LiteralPath $deskrExe)) {
        $pids = ($running | ForEach-Object { "$($_.ProcessName):$($_.Id)" }) -join ', '
        Write-Log "Sending graceful --shutdown to running installed processes: $pids"
        try { & $deskrExe --shutdown | Out-Null } catch {}
    }
    $deadline = (Get-Date).AddSeconds(10)
    while ((Get-Date) -lt $deadline) {
        $alive = @(Get-InstalledProcesses $normDir)
        if ($alive.Count -eq 0) {
            Write-Log "All Deskr processes in '$installDir' have exited."
            return
        }
        Start-Sleep -Milliseconds 150
    }
    $stubborn = @(Get-InstalledProcesses $normDir)
    if ($stubborn.Count -gt 0) {
        $pids = ($stubborn | ForEach-Object { "$($_.ProcessName):$($_.Id)" }) -join ', '
        Write-Log "Force-stopping lingering Deskr processes: $pids"
        $stubborn | Stop-Process -Force -ErrorAction SilentlyContinue
        $forceDeadline = (Get-Date).AddSeconds(5)
        while ((Get-Date) -lt $forceDeadline) {
            if (@(Get-InstalledProcesses $normDir).Count -eq 0) { break }
            Start-Sleep -Milliseconds 150
        }
    }
}

function Copy-FileLockSafe([string]$src, [string]$dst) {
    $parent = Split-Path -Parent $dst
    if (-not (Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Force -Path $parent | Out-Null }
    try {
        Copy-Item -LiteralPath $src -Destination $dst -Force -ErrorAction Stop
    } catch {
        if (Test-Path -LiteralPath $dst) {
            $aside = "$dst.old.$PID"
            Write-Log "Locked file '$dst' -> renaming aside to '$aside'"
            Move-Item -LiteralPath $dst -Destination $aside -Force -ErrorAction Stop
            Copy-Item -LiteralPath $src -Destination $dst -Force -ErrorAction Stop
        } else {
            throw
        }
    }
}

function Apply-ZipUpdate {
    New-Item -ItemType Directory -Force -Path $extractDir, $backupDir | Out-Null
    Write-Log "Extracting ZIP archive '$artifact' into '$extractDir'"
    & tar.exe -xf $artifact -C $extractDir
    if ($LASTEXITCODE -ne 0) { throw "tar.exe failed with exit code $LASTEXITCODE" }
    $topEntries = @(Get-ChildItem -LiteralPath $extractDir)
    $payloadRoot = if ($topEntries.Count -eq 1 -and $topEntries[0].PSIsContainer) { $topEntries[0].FullName } else { $extractDir }

    Get-ChildItem -LiteralPath $installDir -Filter '*.old*' -File -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue
    foreach ($f in @('deskr.exe', 'deskr-center.exe', 'deskr_xaml_styler.dll', 'deskr_shell_menu.dll')) {
        $cur = Join-Path $installDir $f
        if (Test-Path -LiteralPath $cur) { Copy-Item -LiteralPath $cur -Destination (Join-Path $backupDir $f) -Force }
    }
    try {
        $copied = 0
        Get-ChildItem -LiteralPath $payloadRoot -Recurse -File | ForEach-Object {
            $rel = $_.FullName.Substring($payloadRoot.Length).TrimStart('\', '/')
            if ($rel -ieq 'portable.flag' -and (-not $isPortable)) { return }
            if ($rel -imatch '^data(\\|/|$)') { return }
            Copy-FileLockSafe $_.FullName (Join-Path $installDir $rel)
            $copied++
        }
        Write-Log "ZIP upgrade copied $copied files into '$installDir'."
    } catch {
        Write-Log "ZIP upgrade failed ($($_.Exception.Message)); rolling back backed-up binaries."
        foreach ($f in @('deskr.exe', 'deskr-center.exe', 'deskr_xaml_styler.dll', 'deskr_shell_menu.dll')) {
            $bak = Join-Path $backupDir $f
            if (Test-Path -LiteralPath $bak) { Copy-Item -LiteralPath $bak -Destination (Join-Path $installDir $f) -Force -ErrorAction SilentlyContinue }
        }
        throw
    }
}

function Apply-ExeUpdate {
    $cleanDir = $installDir.TrimEnd('\')
    # NSIS strict contract: /D=<dir> MUST be the final argument and MUST NOT be quoted.
    $nsisArgs = "/S /D=$cleanDir"
    Write-Log "Launching NSIS silent upgrade: `"$artifact`" $nsisArgs (DESKR_UPGRADE=1)"
    $psi = [System.Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = $artifact
    $psi.Arguments = $nsisArgs
    $psi.WorkingDirectory = Split-Path -Parent $artifact
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.EnvironmentVariables['DESKR_INSTALL_DIR'] = $cleanDir
    $psi.EnvironmentVariables['DESKR_UPGRADE'] = '1'
    $proc = [System.Diagnostics.Process]::new()
    $proc.StartInfo = $psi
    if (-not $proc.Start()) {
        throw "Failed to start NSIS installer process '$artifact'"
    }
    Write-Log "NSIS installer started with PID=$($proc.Id); waiting for exit..."
    $proc.WaitForExit()
    $code = $proc.ExitCode
    $proc.Dispose()
    Write-Log "NSIS installer exited with code $code."
    if ($code -ne 0) {
        throw "NSIS installer exited with non-zero code $code"
    }
}

function Relaunch-Deskr {
    if ($skipRelaunch) {
        Write-Log 'Skipping relaunch (skipRelaunch=true).'
        return
    }
    Start-Sleep -Milliseconds 250
    if ($relaunchCenter -and (Test-Path -LiteralPath $centerExe)) {
        Write-Log "Relaunching Control Center: `"$centerExe`" (cwd=`"$installDir`")"
        $launched = Start-Process -FilePath $centerExe -WorkingDirectory $installDir -PassThru
        Write-Log "Launched deskr-center.exe PID=$($launched.Id)."
        Start-Sleep -Milliseconds 1500
        $aliveCenter = [bool](Get-Process -Id $launched.Id -ErrorAction SilentlyContinue)
        $aliveEngine = @(Get-InstalledProcesses ($installDir.TrimEnd('\').ToLowerInvariant()) | Where-Object { $_.ProcessName -ieq 'deskr' }).Count
        Write-Log "Post-relaunch health check (1.5s): center_alive=$aliveCenter engine_instances=$aliveEngine"
    } elseif (Test-Path -LiteralPath $deskrExe) {
        Write-Log "Relaunching Engine: `"$deskrExe`" --host (cwd=`"$installDir`")"
        $launched = Start-Process -FilePath $deskrExe -ArgumentList '--host' -WorkingDirectory $installDir -PassThru
        Write-Log "Launched deskr.exe PID=$($launched.Id)."
    } else {
        Write-Log "WARNING: Neither deskr-center.exe nor deskr.exe found in '$installDir' after upgrade."
    }
}

try {
    $artifactLen = if (Test-Path -LiteralPath $artifact) { (Get-Item -LiteralPath $artifact).Length } else { -1 }
    Write-Log "=== Deskr updater started: target=v$targetVersion kind=$kind portable=$isPortable waitPid=$waitPid ==="
    Write-Log "Artifact: '$artifact' ($artifactLen bytes) -> installDir='$installDir'"
    Write-Log "Pre-upgrade versions: deskr.exe=$(Get-BinaryVersion $deskrExe), deskr-center.exe=$(Get-BinaryVersion $centerExe)"

    Stop-InstalledDeskr
    if ($kind -eq 'zip') { Apply-ZipUpdate } else { Apply-ExeUpdate }

    Write-Log "Post-upgrade versions: deskr.exe=$(Get-BinaryVersion $deskrExe), deskr-center.exe=$(Get-BinaryVersion $centerExe)"
    $updateSucceeded = $true
    Relaunch-Deskr
    Write-Log "=== Deskr updater finished successfully (target=v$targetVersion) ==="
} catch {
    $updateSucceeded = $false
    Write-Log "ERROR: Upgrade failed at line $($_.InvocationInfo.ScriptLineNumber): $($_.Exception.Message)"
    throw
} finally {
    Remove-Item -LiteralPath $workDir -Recurse -Force -ErrorAction SilentlyContinue
    if ($updateSucceeded) {
        if ($cleanupDir -and (Test-Path -LiteralPath $cleanupDir)) {
            try {
                $tempNorm = [System.IO.Path]::GetFullPath($env:TEMP).TrimEnd('\').ToLowerInvariant()
                $cleanNorm = [System.IO.Path]::GetFullPath($cleanupDir).TrimEnd('\').ToLowerInvariant()
                if ($cleanNorm.StartsWith($tempNorm + '\')) {
                    Remove-Item -LiteralPath $cleanupDir -Recurse -Force -ErrorAction SilentlyContinue
                    Write-Log "Cleaned verified staging directory '$cleanupDir'."
                }
            } catch {}
        }
    } elseif ($cleanupDir) {
        Write-Log "Preserving verified staging directory '$cleanupDir' for retry after failure."
    }
    if ($selfScript -and (Test-Path -LiteralPath $selfScript)) {
        Remove-Item -LiteralPath $selfScript -Force -ErrorAction SilentlyContinue
    }
}
