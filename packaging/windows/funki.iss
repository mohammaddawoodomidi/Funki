; SPDX-License-Identifier: MIT
; Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
; Inno Setup script. Build with:  iscc /DAppVersion=1.0.0 packaging\windows\funki.iss
#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif

[Setup]
AppId={{6B0C3E0A-4F37-4C7E-9E52-5B3D1C0F9A11}
AppName=Funki
AppVersion={#AppVersion}
AppPublisher=MDO
AppCopyright=Copyright (c) 2026 MDO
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
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\NOTICE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

; AppUserModelID must match the one set in src/main.rs, so the pinned shortcut,
; the running window and the taskbar button are one and the same, with this icon.
[Icons]
Name: "{autoprograms}\Funki"; Filename: "{app}\funki.exe"; IconFilename: "{app}\funki.ico"; AppUserModelID: "io.github.funki.Funki"
Name: "{autodesktop}\Funki"; Filename: "{app}\funki.exe"; IconFilename: "{app}\funki.ico"; AppUserModelID: "io.github.funki.Funki"; Tasks: desktopicon

; Uninstalling removes everything Funki made for itself. The learner is asked first whether their
; own decks, notes, settings and progress go too (see [Code]); the question is answered "delete"
; by default, so a plain uninstall leaves nothing behind.
[UninstallDelete]
Type: files; Name: "{app}\install.id"
Type: files; Name: "{app}\funki.log"
Type: files; Name: "{app}\funki.log.old"
Type: files; Name: "{%TEMP}\funki.log"
Type: files; Name: "{userappdata}\funki\Funki\data\funki.log"
Type: files; Name: "{userappdata}\funki\Funki\data\funki.log.old"
Type: files; Name: "{userappdata}\funki\Funki\data\renderer.txt"
Type: files; Name: "{userappdata}\funki\Funki\data\ready.flag"
Type: files; Name: "{userappdata}\funki\Funki\data\funki.lock"
Type: filesandordirs; Name: "{userappdata}\funki\Funki\data\import-*"
Type: dirifempty; Name: "{app}"

[CustomMessages]
english.KeepData=Delete your Funki decks, notes, settings and progress too?%n%nYes: delete everything, leaving nothing behind.%nNo: keep them, so that installing Funki again later brings everything back.%n%nTip: if you may want them later, choose No, or cancel and use Settings > Backup and restore in Funki first.
german.KeepData=Auch deine Funki-Decks, Notizen, Einstellungen und deinen Fortschritt löschen?%n%nJa: alles löschen, nichts bleibt zurück.%nNein: behalten, damit eine spätere Neuinstallation alles zurückbringt.%n%nTipp: Wenn du sie später brauchen könntest, wähle Nein oder brich ab und sichere zuerst in Funki unter Einstellungen > Sichern und wiederherstellen.
spanish.KeepData=¿Borrar también tus mazos, notas, ajustes y progreso de Funki?%n%nSí: borrar todo, sin dejar nada.%nNo: conservarlos, para que una reinstalación posterior lo recupere todo.%n%nConsejo: si podrías necesitarlos, elige No, o cancela y haz antes una copia en Funki > Ajustes > Copias y restauración.
turkish.KeepData=Funki desteleriniz, notlarınız, ayarlarınız ve ilerlemeniz de silinsin mi?%n%nEvet: her şeyi sil, arkada hiçbir şey kalmasın.%nHayır: sakla; Funki’yi daha sonra yeniden kurarsanız her şey geri gelir.%n%nİpucu: ileride gerekebilirse Hayır’ı seçin ya da iptal edip önce Funki’de Ayarlar > Yedekle ve geri yükle bölümünü kullanın.

[Registry]
; A leftover "run as administrator" compatibility flag on this path (set by an earlier attempt or an
; older copy) would make Windows demand elevation for a program that needs none. Remove it.
Root: HKCU; Subkey: "Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers"; ValueName: "{app}\funki.exe"; Flags: deletevalue
Root: HKLM; Subkey: "Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers"; ValueName: "{app}\funki.exe"; Flags: deletevalue; Check: IsAdminInstallMode

[Run]
; shellexec starts Funki the way Explorer does. Windows then decides about elevation itself, and a
; per-user install can no longer stop with "CreateProcess failed; code 740".
Filename: "{app}\funki.exe"; Description: "{cm:LaunchProgram,Funki}"; Flags: shellexec nowait postinstall skipifsilent runasoriginaluser

[Code]
// A fresh installation gets its own code, kept next to the program. Funki compares it with the code
// it saw last, and when they differ and old data is found it asks whether to use that data or start
// from scratch. Updating over an existing install keeps the file, so updates do not ask.
procedure CurStepChanged(CurStep: TSetupStep);
var
  Marker: String;
begin
  if CurStep = ssPostInstall then
  begin
    Marker := ExpandConstant('{app}\install.id');
    if not FileExists(Marker) then
      SaveStringToFile(Marker, GetDateTimeString('yyyymmddhhnnss', #0, #0) + '-' + IntToStr(Random(1000000)), False);
  end;
end;

function HasSwitch(Name: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), Name) = 0 then
      Result := True;
end;

// Asks before touching the learner's own data. The default answer deletes everything. A silent
// uninstall (an updater or an IT tool) keeps the data unless it is given /PURGE.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Purge: Boolean;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    if UninstallSilent() then
      Purge := HasSwitch('/PURGE')
    else
      Purge := MsgBox(CustomMessage('KeepData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON1) = IDYES;
    if Purge then
    begin
      DelTree(ExpandConstant('{userappdata}\funki'), True, True, True);
      DelTree(ExpandConstant('{localappdata}\funki'), True, True, True);
    end;
  end;
end;
