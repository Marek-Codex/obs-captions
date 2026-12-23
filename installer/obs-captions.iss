#ifndef AppVersion
  #define AppVersion "1.1.4"
#endif
#ifndef StageRoot
  #define StageRoot "..\dist\stage"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

#define MyAppName "OBS Captions (Plexus Forge)"
#define MyAppId "{{9F2C6B14-7A3D-4E58-B9C1-2D8F4A6E1055}"

[Setup]
AppId={#MyAppId}
AppName={#MyAppName}
AppVersion={#AppVersion}
AppPublisher=Plexus Forge (MarekCodex)
AppPublisherURL=https://marekcodex.tv
AppSupportURL=https://github.com/Marek-Codex/obs-captions/issues
AppUpdatesURL=https://github.com/Marek-Codex/obs-captions/releases
LicenseFile=..\LICENSE
DefaultDirName={autopf}\OBS Captions
DisableDirPage=yes
DisableProgramGroupPage=yes
; Keep ProgramData\obs-studio\plugins\ completely clean (DLL + data only).
UninstallFilesDir={autopf}\OBS Captions
UninstallDisplayName={#MyAppName}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes
OutputDir={#OutputDir}
OutputBaseFilename=obs-captions-{#AppVersion}-windows-x64-installer

[Types]
Name: "suite"; Description: "OBS Captions Suite (Full — Recommended)"
Name: "mini"; Description: "OBS Captions Mini (Set-and-forget minimal)"

[Components]
Name: "suite"; Description: "OBS Captions Suite — full sidebar, multi-source, outputs, filters, transcripts & advanced controls"; Types: suite; Flags: exclusive
Name: "mini"; Description: "OBS Captions Mini — single compact window (mic + optional 2nd source, stream CC, overlay, preview dock)"; Types: mini; Flags: exclusive

[Files]
; Suite edition
Source: "{#StageRoot}\obs-captions-suite\obs-captions-suite.dll"; DestDir: "{commonappdata}\obs-studio\plugins\obs-captions-suite"; Components: suite; Flags: ignoreversion
Source: "{#StageRoot}\obs-captions-suite\data\fonts\OpenDyslexic-Regular.otf"; DestDir: "{commonappdata}\obs-studio\plugins\obs-captions-suite\data\fonts"; Components: suite; Flags: ignoreversion
Source: "{#StageRoot}\obs-captions-suite\data\locale\en-US.ini"; DestDir: "{commonappdata}\obs-studio\plugins\obs-captions-suite\data\locale"; Components: suite; Flags: ignoreversion

; Mini edition
Source: "{#StageRoot}\obs-captions-mini\obs-captions-mini.dll"; DestDir: "{commonappdata}\obs-studio\plugins\obs-captions-mini"; Components: mini; Flags: ignoreversion
Source: "{#StageRoot}\obs-captions-mini\data\fonts\OpenDyslexic-Regular.otf"; DestDir: "{commonappdata}\obs-studio\plugins\obs-captions-mini\data\fonts"; Components: mini; Flags: ignoreversion
Source: "{#StageRoot}\obs-captions-mini\data\locale\en-US.ini"; DestDir: "{commonappdata}\obs-studio\plugins\obs-captions-mini\data\locale"; Components: mini; Flags: ignoreversion

; Shared documentation stored with uninstaller
Source: "{#StageRoot}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageRoot}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[InstallDelete]
; Switching editions removes the other edition cleanly so both never fight over the same mic/GPU.
Type: filesandordirs; Name: "{commonappdata}\obs-studio\plugins\obs-captions-mini"; Components: suite
Type: filesandordirs; Name: "{commonappdata}\obs-studio\plugins\obs-captions-suite"; Components: mini

[UninstallDelete]
Type: filesandordirs; Name: "{commonappdata}\obs-studio\plugins\obs-captions-suite"
Type: filesandordirs; Name: "{commonappdata}\obs-studio\plugins\obs-captions-mini"
Type: filesandordirs; Name: "{app}"

[Code]
function IsObsRunning(): Boolean;
var
  ResultCode: Integer;
begin
  Result := Exec(
    ExpandConstant('{cmd}'),
    '/C tasklist /FI "IMAGENAME eq obs64.exe" 2>nul | find /I "obs64.exe" >nul',
    '',
    SW_HIDE,
    ewWaitUntilTerminated,
    ResultCode
  ) and (ResultCode = 0);
end;

function WaitForObsClosed(ActionText: String; IsSilent: Boolean): Boolean;
begin
  while IsObsRunning() do
  begin
    if IsSilent then
    begin
      Result := False;
      Exit;
    end;
    if MsgBox(
      'OBS Studio is currently running.' + #13#10 + #13#10 +
      'Please close OBS Studio and click Retry to continue ' + ActionText + ', or Cancel to exit.',
      mbError,
      MB_RETRYCANCEL
    ) = IDCANCEL then
    begin
      Result := False;
      Exit;
    end;
  end;
  Result := True;
end;

procedure CleanupLegacyPlugin(PluginDir, DllName: String);
var
  LegacyBin: String;
  BinDir: String;
begin
  if not FileExists(PluginDir + '\' + DllName) then
    Exit;

  LegacyBin := PluginDir + '\bin\64bit';
  if FileExists(LegacyBin + '\' + DllName) then
    DeleteFile(LegacyBin + '\' + DllName);
  if DirExists(LegacyBin) then
    RemoveDir(LegacyBin);
  BinDir := PluginDir + '\bin';
  if DirExists(BinDir) then
    RemoveDir(BinDir);
  if FileExists(PluginDir + '\LICENSE') then
    DeleteFile(PluginDir + '\LICENSE');
end;

function InitializeSetup(): Boolean;
var
  ExistingVer: String;
  UninstallKey: String;
  SuiteDll: String;
  SuiteLegacyDll: String;
  MiniDll: String;
  MiniLegacyDll: String;
begin
  Result := WaitForObsClosed('installing', WizardSilent());
  if not Result then
    Exit;

  UninstallKey := 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{9F2C6B14-7A3D-4E58-B9C1-2D8F4A6E1055}_is1';
  SuiteDll := ExpandConstant('{commonappdata}\obs-studio\plugins\obs-captions-suite\obs-captions-suite.dll');
  SuiteLegacyDll := ExpandConstant('{commonappdata}\obs-studio\plugins\obs-captions-suite\bin\64bit\obs-captions-suite.dll');
  MiniDll := ExpandConstant('{commonappdata}\obs-studio\plugins\obs-captions-mini\obs-captions-mini.dll');
  MiniLegacyDll := ExpandConstant('{commonappdata}\obs-studio\plugins\obs-captions-mini\bin\64bit\obs-captions-mini.dll');

  if RegQueryStringValue(HKLM, UninstallKey, 'DisplayVersion', ExistingVer) then
  begin
    if not WizardSilent() then
    begin
      if ExistingVer = '{#AppVersion}' then
      begin
        if MsgBox(
          '{#MyAppName} v{#AppVersion} is already installed.' + #13#10 + #13#10 +
          'Do you want to repair/reinstall or switch editions?' + #13#10 +
          '(Your downloaded models in %APPDATA%\obs-captions\models will be kept.)',
          mbConfirmation,
          MB_YESNO
        ) = IDNO then
        begin
          Result := False;
          Exit;
        end;
      end
      else
      begin
        if MsgBox(
          '{#MyAppName} v' + ExistingVer + ' is currently installed.' + #13#10 + #13#10 +
          'Do you want to upgrade/replace it with v{#AppVersion}?' + #13#10 +
          '(Your downloaded models in %APPDATA%\obs-captions\models will be kept.)',
          mbConfirmation,
          MB_YESNO
        ) = IDNO then
        begin
          Result := False;
          Exit;
        end;
      end;
    end;
  end
  else if (FileExists(SuiteDll) or FileExists(SuiteLegacyDll) or FileExists(MiniDll) or FileExists(MiniLegacyDll)) and (not WizardSilent()) then
  begin
    if MsgBox(
      'An existing manual installation of OBS Captions (Suite or Mini) was detected.' + #13#10 + #13#10 +
      'Continue to replace it with the selected edition?' + #13#10 +
      '(Your downloaded models in %APPDATA%\obs-captions\models will be kept.)',
      mbConfirmation,
      MB_YESNO
    ) = IDNO then
    begin
      Result := False;
      Exit;
    end;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    if WizardIsComponentSelected('suite') then
      CleanupLegacyPlugin(ExpandConstant('{commonappdata}\obs-studio\plugins\obs-captions-suite'), 'obs-captions-suite.dll');
    if WizardIsComponentSelected('mini') then
      CleanupLegacyPlugin(ExpandConstant('{commonappdata}\obs-studio\plugins\obs-captions-mini'), 'obs-captions-mini.dll');
  end;
end;

function InitializeUninstall(): Boolean;
begin
  Result := WaitForObsClosed('uninstalling', UninstallSilent());
end;
