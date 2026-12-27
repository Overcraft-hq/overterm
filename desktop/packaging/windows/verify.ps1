# Checks what package.ps1 made by using it as a person would, silently
# (docs/rust.md, Packages): installs it for this user, looks at what it put
# where, starts the app, removes it and looks again — the settings folder
# must still be there.
#
#   desktop\packaging\windows\verify.ps1 -Setup <the setup .exe> [-Signed]
#
# -Signed: every program, duckdb.dll and the installer must carry a valid
# Authenticode signature. Without it their state is only said.
# Runs on a machine nobody uses (CI): it installs and removes Overterm there.

param(
    [Parameter(Mandatory)] [string] $Setup,
    [switch] $Signed
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$Setup = (Resolve-Path $Setup).Path
$Folder = Join-Path $env:LOCALAPPDATA "Programs\Overterm"
$Expected = "overterm-app.exe", "overterm-model.exe", "overterm-page.exe", "overterm-picture.exe", "duckdb.dll",
    "overterm.ico", "licenses\index.json", "unins000.exe"
$script:failed = $false
function Fail([string] $what) { Write-Host "FAIL: $what"; $script:failed = $true }

function Show-Signature([string] $file) {
    $signature = Get-AuthenticodeSignature $file
    $signer = if ($signature.SignerCertificate) { $signature.SignerCertificate.Subject } else { "" }
    Write-Host ("    {0,-24} {1} {2}" -f (Split-Path -Leaf $file), $signature.Status, $signer)
    if ($Signed -and $signature.Status -ne "Valid") { Fail "$file isn't validly signed: $($signature.Status)" }
}

Write-Host "==> $Setup ($([math]::Round((Get-Item $Setup).Length / 1MB, 1)) MB)"
Show-Signature $Setup

# The person's settings, made before: removing Overterm must leave them.
$settings = Join-Path $env:APPDATA "Overterm"
New-Item -ItemType Directory -Force $settings | Out-Null
$kept = Join-Path $settings "kept-by-uninstall.txt"
Set-Content -Path $kept -Value "the uninstaller must leave this"

Write-Host "==> installing for this user"
$log = Join-Path ([IO.Path]::GetTempPath()) "overterm-setup.log"
$install = Start-Process -FilePath $Setup -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CURRENTUSER", "/LOG=`"$log`"" -Wait -PassThru
if ($install.ExitCode -ne 0) { Get-Content $log -Tail 40; throw "the installer ended with $($install.ExitCode)" }
foreach ($file in $Expected) {
    if (-not (Test-Path (Join-Path $Folder $file))) { Fail "no $file in $Folder" }
}
Get-ChildItem $Folder | Where-Object { $_.Extension -in '.exe', '.dll' } | ForEach-Object { Show-Signature $_.FullName }
$shortcut = Join-Path ([Environment]::GetFolderPath("Programs")) "Overterm.lnk"
if (-not (Test-Path $shortcut)) { Fail "no Start menu shortcut at $shortcut" }
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{4418E509-C50B-4084-985F-3355EA3F4BFE}_is1"
if (Test-Path $uninstallKey) {
    $entry = Get-ItemProperty $uninstallKey
    Write-Host "    Apps & features: $($entry.DisplayName) $($entry.DisplayVersion), $($entry.Publisher)"
} else {
    Fail "not in Apps & features ($uninstallKey)"
}

# Still running after 20 s: it started, found its DLLs and opened its window.
Write-Host "==> starting the installed app"
$app = Start-Process -FilePath (Join-Path $Folder "overterm-app.exe") -PassThru
Start-Sleep -Seconds 20
if ($app.HasExited) {
    Fail "the app ended with $($app.ExitCode) before 20 s"
} else {
    Write-Host "    running after 20 s (pid $($app.Id))"
    Stop-Process -Id $app.Id -Force
    $app.WaitForExit(10000) | Out-Null
}

# The uninstaller copies itself away and goes on from there: wait for the
# folder rather than for the process.
Write-Host "==> removing it"
$uninstall = Start-Process -FilePath (Join-Path $Folder "unins000.exe") -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART" -Wait -PassThru
if ($uninstall.ExitCode -ne 0) { Fail "the uninstaller ended with $($uninstall.ExitCode)" }
$deadline = (Get-Date).AddSeconds(60)
while ((Test-Path (Join-Path $Folder "overterm-app.exe")) -and (Get-Date) -lt $deadline) { Start-Sleep -Seconds 1 }
if (Test-Path (Join-Path $Folder "overterm-app.exe")) { Fail "overterm-app.exe is still in $Folder" }
if (Test-Path $Folder) { Write-Host "    left in $Folder`: $((Get-ChildItem -Recurse $Folder).FullName -join ', ')" }
if (Test-Path $shortcut) { Fail "the Start menu shortcut is still there" }
if (Test-Path $uninstallKey) { Fail "still in Apps & features" }
if (-not (Test-Path $kept)) { Fail "the uninstaller removed the settings folder's file" }

if ($script:failed) { throw "the installer isn't as it should be" }
Write-Host "==> installed, started, removed; the settings stayed"
