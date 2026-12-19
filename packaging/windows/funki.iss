; Inno Setup script. Build with:  iscc /DAppVersion=1.0.0 packaging\windows\funki.iss
#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif

[Setup]
AppId={{6B0C3E0A-4F37-4C7E-9E52-5B3D1C0F9A11}
AppName=Funki
AppVersion={#AppVersion}
AppPublisher=Funki contributors
DefaultDirName={autopf}\Funki
DefaultGroupName=Funki
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\funki.exe
SetupIconFile=..\..\assets\icons\funki.ico
OutputDir=..\..\dist
OutputBaseFilename=Funki-{#AppVersion}-windows-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "turkish"; MessagesFile: "compiler:Languages\Turkish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\..\target\release\funki.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\assets\icons\funki.ico"; DestDir: "{app}"; Flags: ignoreversion

; AppUserModelID must match the one set in src/main.rs, so the pinned shortcut,
; the running window and the taskbar button are one and the same, with this icon.
[Icons]
Name: "{autoprograms}\Funki"; Filename: "{app}\funki.exe"; IconFilename: "{app}\funki.ico"; AppUserModelID: "io.github.funki.Funki"
Name: "{autodesktop}\Funki"; Filename: "{app}\funki.exe"; IconFilename: "{app}\funki.ico"; AppUserModelID: "io.github.funki.Funki"; Tasks: desktopicon

; Uninstalling removes what Funki made for itself: logs and start-up notes. Decks, notes,
; settings and progress live in %APPDATA%\funki\Funki\data and are kept (see [Code] below), so
; a later reinstall picks up where the learner left off.
[UninstallDelete]
Type: files; Name: "{app}\funki.log"
Type: files; Name: "{app}\funki.log.old"
Type: files; Name: "{userappdata}\funki\Funki\data\funki.log"
Type: files; Name: "{userappdata}\funki\Funki\data\funki.log.old"
Type: files; Name: "{userappdata}\funki\Funki\data\renderer.txt"
Type: files; Name: "{userappdata}\funki\Funki\data\ready.flag"
Type: files; Name: "{userappdata}\funki\Funki\data\funki.lock"
Type: filesandordirs; Name: "{userappdata}\funki\Funki\data\import-*"
Type: dirifempty; Name: "{app}"

[CustomMessages]
KeepData=Keep your decks, notes, settings and progress?%n%nChoose Yes to keep them, so that installing Funki again later brings everything back (recommended).%nChoose No to delete them as well.

[Run]
Filename: "{app}\funki.exe"; Description: "{cm:LaunchProgram,Funki}"; Flags: nowait postinstall skipifsilent

[Code]
// Asks before touching the learner's own data. A silent uninstall (for example one run by an
// updater or an IT tool) always keeps it.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataRoot: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    DataRoot := ExpandConstant('{userappdata}\funki');
    if DirExists(DataRoot) and (not UninstallSilent()) then
    begin
      if MsgBox(CustomMessage('KeepData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON1) = IDNO then
        DelTree(DataRoot, True, True, True);
    end;
  end;
end;
