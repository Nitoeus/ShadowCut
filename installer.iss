; Built by scripts\package.ps1, which passes the version and the folder with the files.
#ifndef AppVersion
  #error Use scripts\package.ps1
#endif

[Setup]
AppId={{C2F4B6D1-3E58-4A97-B0C6-7D1E92A85F34}
AppName=ShadowCut
AppVersion={#AppVersion}
AppPublisher=Nitoeus
AppPublisherURL=https://github.com/Nitoeus/ShadowCut
DefaultDirName={autopf}\ShadowCut
; For the current user only, so no administrator rights are needed.
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
OutputDir=releases
OutputBaseFilename=ShadowCut-{#AppVersion}-Setup
SetupIconFile=assets\icon.ico
UninstallDisplayIcon={app}\ShadowCut.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
MinVersion=10.0.22000
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; PrepareToInstall closes it instead, so that a recording is finished properly.
CloseApplications=no

[Languages]
Name: "turkish"; MessagesFile: "compiler:Languages\Turkish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
turkish.StillRuns=ShadowCut kapanmadı. Saatin yanındaki simgesinden çıkıp yeniden dene.
english.StillRuns=ShadowCut did not close. Quit it from its icon next to the clock and try again.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[InstallDelete]
; Newer versions may use libraries with other names.
Type: files; Name: "{app}\*.dll"

[Files]
; First, because PrepareToInstall already needs it.
Source: "{#SourceDir}\ShadowCut.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\*"; DestDir: "{app}"; Excludes: "\ShadowCut.exe"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\ShadowCut"; Filename: "{app}\ShadowCut.exe"
Name: "{autodesktop}\ShadowCut"; Filename: "{app}\ShadowCut.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\ShadowCut.exe"; Description: "{cm:LaunchProgram,ShadowCut}"; Flags: nowait postinstall skipifsilent
; An update from inside the program runs silently and opens it again.
Filename: "{app}\ShadowCut.exe"; Flags: nowait skipifnotsilent

[UninstallRun]
Filename: "{app}\ShadowCut.exe"; Parameters: "--quit"; RunOnceId: "QuitShadowCut"

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';

{ Also closes a portable copy, because only one can record. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  ExtractTemporaryFile('ShadowCut.exe');
  if Exec(ExpandConstant('{tmp}\ShadowCut.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0) then
    Result := ''
  else
    Result := CustomMessage('StillRuns');
end;

{ The setting "Start with Windows" belongs to the program, and another copy may have changed it. }
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Command: String;
begin
  if (Step = usPostUninstall)
    and RegQueryStringValue(HKCU, RunKey, 'ShadowCut', Command)
    and (Pos(Lowercase(ExpandConstant('{app}\')), Lowercase(Command)) > 0) then
    RegDeleteValue(HKCU, RunKey, 'ShadowCut');
end;
