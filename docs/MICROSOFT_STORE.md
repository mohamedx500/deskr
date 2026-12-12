# Microsoft Store Packaging, Local Testing & Partner Center Submission Guide

Deskr includes complete Microsoft Store MSIX packaging support with Store-compliant behavior:

- **Zero Admin / UAC elevation**: Both `deskr.exe` and `deskr-center.exe` run strictly at `mediumIL` (`asInvoker`) with only `<rescap:Capability Name="runFullTrust" />`.
- **Automatic Store-aware self-updater bypass**: `GetCurrentPackageFullName` detects MSIX package identity at runtime and disables/hides GitHub self-update checks and downloads (Microsoft Store manages all Store updates natively).
- **Task Manager & Settings Startup sync**: Uses `<desktop:StartupTask TaskId="DeskrEngineStartupTask" Enabled="false" DisplayName="Deskr" />` backed by WinRT `Windows.ApplicationModel.StartupTask`. When enabled, Windows launches `deskr.exe` directly into the lightweight background engine (`--host`) with no Control Center popup.
- **Native Windows 11 Desktop Context Menu**: Bundled `deskr_shell_menu.dll` is registered natively via `windows.fileExplorerContextMenus` + `windows.comServer` (no Developer Mode or Sparse MSIX needed).
- **Clean uninstall**: Writable data (`config.toml`, `deskr.redb`, caches, logs) redirects cleanly inside the package's `LocalCache\Local\deskr` container and is automatically removed on uninstall.

---

## 1. Prerequisites

1. **Windows 10/11 SDK** (includes `makeappx.exe`, `makepri.exe`, `signtool.exe`, and `rc.exe`).
2. **Microsoft Partner Center Developer Account** with a reserved app name under *Apps and games -> Product management -> Product identity*:
   - `Package/Identity/Name` (e.g. `12345YourPublisher.Deskr`)
   - `Package/Identity/Publisher` (e.g. `CN=XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX`)
   - `Package/Properties/PublisherDisplayName` (e.g. `Your Publisher Name`)

---

## 2. Build & Test Locally Before Store Submission

### Step A — Build a locally self-signed MSIX
```powershell
.\scripts\package-msix.ps1 -SelfSign
```
This builds all release binaries (`deskr.exe`, `deskr-center.exe`, `deskr_xaml_styler.dll`, `deskr_shell_menu.dll`), verifies zero `requireAdministrator` manifests, compiles `resources.pri` with the full high-DPI asset set, packs `dist\deskr-1.0.0-windows-x64.msix`, and exports `dist\deskr-dev-test.cer`.

### Step B — Trust the local test certificate & sideload
Run PowerShell **as Administrator** once to trust your local dev certificate (not needed for end users installing from Microsoft Store):
```powershell
Import-Certificate -FilePath .\dist\deskr-dev-test.cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople
```
Then install the package as your normal (non-admin) user:
```powershell
Add-AppxPackage .\dist\deskr-1.0.0-windows-x64.msix
```

### Step C — Verify All Features Inside the Store Container
1. Launch **Deskr** from the Start Menu -> verify the Control Center opens and the engine starts automatically with Desktop Boxes, themes, and active settings alive immediately.
2. Double-click empty desktop space twice -> verify Boxes hide cleanly and restore to exact positions/Z-order on the second double-click.
3. Open **Settings -> Start Deskr Engine at Sign-In** -> toggle ON, open **Task Manager -> Startup apps**, confirm **Deskr** appears with its official icon as **Enabled**, toggle it in Task Manager, switch back to Deskr Settings, and confirm live sync.
4. Open **About** -> confirm the **Managed by Microsoft Store** badge is shown and GitHub self-updating is disabled.
5. Right-click empty desktop -> confirm the **Deskr** top-level submenu works cleanly.
6. Uninstall **Deskr** from *Settings -> Apps -> Installed apps* -> verify clean exit, native desktop icons restored, and zero leftover files.

### Step D — Run Windows App Certification Kit (WACK)
Open **Windows App Cert Kit** (installed with Windows SDK) -> select **Validate a Store App** -> pick the installed **Deskr** package -> run the full suite and confirm **PASSED**.

### Step E — Clean up local dev install & test certificate
```powershell
Get-AppxPackage Deskr.DesktopSuite | Remove-AppxPackage
```

---

## 3. Build the Final Partner Center Submission Package

> **Important:** Do **not** self-sign the package you upload to Microsoft Partner Center — Microsoft signs Store packages with the Microsoft Store certificate during certification.

Run `package-msix.ps1` with your exact Partner Center values:
```powershell
.\scripts\package-msix.ps1 `
  -IdentityName "YOUR_PARTNER_CENTER_IDENTITY_NAME" `
  -Publisher "CN=YOUR_PARTNER_CENTER_PUBLISHER_GUID" `
  -PublisherDisplayName "Your Publisher Display Name" `
  -Version "1.0.0.0"
```

Upload the resulting `dist\deskr-1.0.0-windows-x64.msix` directly in **Partner Center -> Submission -> Packages**.

### Suggested Certification Notes for Microsoft Reviewers
> Deskr is a standard-user (`mediumIL`, zero UAC/elevation) Win32 Desktop Bridge app (`runFullTrust`) that organizes desktop shortcuts into Desktop Boxes and customizes Windows wallpapers, cursors, and Windows 11 XAML shell styling via documented Win32/COM APIs (`IDesktopWallpaper`, `InitializeXamlDiagnosticsEx`, `IExplorerCommand`). The `DeskrEngineStartupTask` startup task is disabled by default (`Enabled="false"`) and strictly opt-in. Self-updating is automatically disabled when packaged for Microsoft Store.
