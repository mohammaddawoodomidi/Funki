; Inno Setup script for the Funki Windows installer.
; Built in CI with:  ISCC /DMyAppVersion=<version> packaging\windows\funki.iss
; Produces dist\Funki-<version>-windows-x64-setup.exe

#ifndef MyAppVersion
  #define MyAppVersion "0.1.0"
#endif
#define MyAppName "Funki"
#define MyAppExe "funki.exe"
; Must match APP_USER_MODEL_ID in src/main.rs so the taskbar groups windows and shows the right icon.
#define MyAppUserModelId "Funki.Flashcards"

[Setup]
AppId={{348640DE-5334-4583-B126-458212CA2ACF}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher=Funki
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
OutputDir=..\..\dist
OutputBaseFilename=Funki-{#MyAppVersion}-windows-x64-setup
SetupIconFile=..\..\assets\icons\funki.ico
UninstallDisplayIcon={app}\funki.ico
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Per-user install by default (no admin prompt); the user can still choose "all users".
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "apkgassoc"; Description: "Offer Funki in the ""Open with"" menu for .apkg files"; GroupDescription: "File types:"

[Files]
Source: "..\..\target\release\{#MyAppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\assets\icons\funki.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExe}"; IconFilename: "{app}\funki.ico"; AppUserModelID: "{#MyAppUserModelId}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExe}"; IconFilename: "{app}\funki.ico"; AppUserModelID: "{#MyAppUserModelId}"; Tasks: desktopicon

[Registry]
; "Open with" entries only (never steals the default app). HKA = HKCU for per-user, HKLM for all-users installs.
Root: HKA; Subkey: "Software\Classes\.apkg\OpenWithProgids"; ValueType: string; ValueName: "Funki.Deck"; ValueData: ""; Flags: uninsdeletevalue; Tasks: apkgassoc
Root: HKA; Subkey: "Software\Classes\Funki.Deck"; ValueType: string; ValueName: ""; ValueData: "Funki deck"; Flags: uninsdeletekey; Tasks: apkgassoc
Root: HKA; Subkey: "Software\Classes\Funki.Deck\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\funki.ico"; Tasks: apkgassoc
Root: HKA; Subkey: "Software\Classes\Funki.Deck\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" ""%1"""; Tasks: apkgassoc

[Run]
Filename: "{app}\{#MyAppExe}"; Description: "Launch {#MyAppName}"; Flags: nowait postinstall skipifsilent
