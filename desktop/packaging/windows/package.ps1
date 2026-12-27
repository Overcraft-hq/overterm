# The Windows preview's installer (docs/rust.md, Packages; issue-tracker#168):
# what `make rust` built, put together and given to Inno Setup.
#
#   desktop\packaging\windows\package.ps1 -Version <v> -DuckDB <dir> [-Out <dir>]
#
# Reads target\release (the app and the three readers that lie beside it),
# target\licenses (make rust-licenses) and duckdb.dll from <dir>
# (Scripts/fetch-duckdb.sh --rust). Writes <out>\Overterm-<v>-x64-setup.exe,
# dist\ by default, and leaves the folder it installs in <out>\stage.
#
# Signing happens only when WINDOWS_CERTIFICATE_PFX (a PFX, base64) is set,
# with WINDOWS_CERTIFICATE_PASSWORD: the certificate goes into this user's
# store for the run, signtool names it by thumbprint — the password is on no
# command line —, every program, the installer and its uninstaller are
# signed and timestamped (duckdb.dll too, unless its own signature is
# valid), and the certificate is removed at the end. Without it the
# installer is unsigned, and says so.

param(
    [Parameter(Mandatory)] [string] $Version,
    [Parameter(Mandatory)] [string] $DuckDB,
    [string] $Out = ""
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$Here = $PSScriptRoot
$Root = (Resolve-Path (Join-Path $Here "..\..\..")).Path
if (-not $Out) { $Out = Join-Path $Root "dist" }
# Inno Setup reads paths from the script's own folder: given whole.
$Out = [IO.Path]::GetFullPath($Out, (Get-Location).Path)
$DuckDB = [IO.Path]::GetFullPath($DuckDB, (Get-Location).Path)
$Programs = "overterm-app", "overterm-model", "overterm-page", "overterm-picture"
$Release = Join-Path $Root "target\release"
$Timestamp = "http://timestamp.digicert.com"

foreach ($program in $Programs) {
    if (-not (Test-Path (Join-Path $Release "$program.exe"))) { throw "$Release\$program.exe isn't built (make rust)" }
}
if (-not (Test-Path (Join-Path $Root "target\licenses\index.json"))) { throw "target\licenses isn't written (make rust-licenses)" }
if (-not (Test-Path (Join-Path $DuckDB "duckdb.dll"))) { throw "$DuckDB has no duckdb.dll (Scripts/fetch-duckdb.sh --rust)" }

# Inno Setup 6: where its installer puts it, for everyone or for this user.
$iscc = @(
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 isn't installed (ISCC.exe)" }

# The folder as it is installed. duckdb.lib only links, and doesn't ship.
New-Item -ItemType Directory -Force $Out | Out-Null
$stage = Join-Path $Out "stage"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory $stage | Out-Null
foreach ($program in $Programs) { Copy-Item (Join-Path $Release "$program.exe") $stage }
Copy-Item (Join-Path $DuckDB "duckdb.dll") $stage
Copy-Item -Recurse (Join-Path $Root "target\licenses") (Join-Path $stage "licenses")

$defines = @("/DAppVersion=$Version", "/DStage=$stage", "/DOutputDir=$Out")
$thumbprint = $null
try {
    if ($env:WINDOWS_CERTIFICATE_PFX) {
        # The newest SDK's signtool for this machine.
        $signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
            Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
        if (-not $signtool) { throw "signtool.exe isn't installed (the Windows SDK)" }
        $signtool = $signtool.FullName

        $pfx = Join-Path ([IO.Path]::GetTempPath()) "overterm-signing-$PID.pfx"
        try {
            [IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:WINDOWS_CERTIFICATE_PFX))
            $password = ConvertTo-SecureString -String "$env:WINDOWS_CERTIFICATE_PASSWORD" -AsPlainText -Force
            $certificate = Import-PfxCertificate -FilePath $pfx -CertStoreLocation Cert:\CurrentUser\My -Password $password
        } finally {
            Remove-Item -Force -ErrorAction SilentlyContinue $pfx
        }
        $thumbprint = @($certificate)[0].Thumbprint
        Write-Host "==> signing with $(@($certificate)[0].Subject)"

        $sign = @("sign", "/sha1", $thumbprint, "/s", "My", "/fd", "sha256", "/tr", $Timestamp, "/td", "sha256")
        # duckdb.dll comes signed by the DuckDB Foundation: theirs is kept.
        $files = @(Get-ChildItem $stage -Filter *.exe) + @(Get-Item (Join-Path $stage "duckdb.dll") |
            Where-Object { (Get-AuthenticodeSignature $_.FullName).Status -ne "Valid" })
        & $signtool @sign @($files.FullName)
        if ($LASTEXITCODE -ne 0) { throw "signtool failed ($LASTEXITCODE)" }
        # Inno Setup signs the installer and the uninstaller it writes inside
        # it with this: $f is the file.
        $defines += "/DSign"
        $defines += "/Soverterm=`"$signtool`" sign /sha1 $thumbprint /s My /fd sha256 /tr $Timestamp /td sha256 `$f"
    } else {
        Write-Host "==> WINDOWS_CERTIFICATE_PFX isn't set: the installer and its programs are unsigned"
    }

    & $iscc /Q @defines (Join-Path $Here "overterm.iss")
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed ($LASTEXITCODE)" }
} finally {
    if ($thumbprint) { Remove-Item -Force -ErrorAction SilentlyContinue "Cert:\CurrentUser\My\$thumbprint" }
}

$setup = Join-Path $Out "Overterm-$Version-x64-setup.exe"
if (-not (Test-Path $setup)) { throw "Inno Setup wrote no $setup" }
Write-Host "==> $setup"
