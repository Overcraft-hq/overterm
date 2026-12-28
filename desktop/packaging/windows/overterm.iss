; The Windows preview's installer (docs/rust.md, Packages; issue-tracker#168),
; compiled by Inno Setup 6 from package.ps1, which passes:
;
;   /DAppVersion=<v>      what the installer and Apps & features say
;   /DStage=<folder>      the programs, duckdb.dll and licenses\, as installed
;   /DOutputDir=<folder>  where Overterm-<v>-x64-setup.exe goes
;   /DSign                when a certificate is there: the uninstaller is
;                         signed by package.ps1's `overterm` sign tool too
;
; Installed for the person alone, under %LOCALAPPDATA%\Programs, unless they
; choose everyone in the first page (then Program Files, as an administrator).
; Removing it removes what it installed and nothing else: settings and state
; in %APPDATA% stay — the person's to delete, never deleted without asking.

#ifndef AppVersion
  #error AppVersion is required: package.ps1 passes it
#endif
#ifndef Stage
  #error Stage is required: package.ps1 passes it
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif

#define AppName "Overterm"
#define AppExe "overterm-app.exe"
; The Swift app's bundle identifier, for the shortcut's AppUserModelID, which
; Windows ties notifications and the taskbar's button to.
#define AppUserModel "io.github.overcraft-hq.overterm"

[Setup]
; Never change: Windows knows an installed Overterm by it.
AppId={{4418E509-C50B-4084-985F-3355EA3F4BFE}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion} (preview)
AppPublisher=Overcraft
AppPublisherURL=https://github.com/Overcraft-hq/overterm
AppSupportURL=https://github.com/Overcraft-hq/overterm/issues
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir={#OutputDir}
OutputBaseFilename={#AppName}-{#AppVersion}-x64-setup
SetupIconFile=overterm.ico
UninstallDisplayIcon={app}\overterm.ico
UninstallDisplayName={#AppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; An open Overterm is closed before its files are replaced or removed.
CloseApplications=yes
RestartApplications=no
#ifdef Sign
SignTool=overterm
SignedUninstaller=yes
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "turkish"; MessagesFile: "compiler:Languages\Turkish.isl"
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
; The readers lie beside the app (it looks for them there), and duckdb.dll
; too: Windows' loader searches the program's own folder first.
Source: "{#Stage}\overterm-app.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\overterm-model.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\overterm-page.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\overterm-picture.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\duckdb.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "overterm.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\overterm.ico"; AppUserModelID: "{#AppUserModel}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\overterm.ico"; AppUserModelID: "{#AppUserModel}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
