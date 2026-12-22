; The Windows installer, built after the release binaries, from the root:
;   iscc /DAppVersion=0.9.0 packaging\windows\portway.iss

#ifndef AppVersion
  #error AppVersion is required
#endif

[Setup]
AppId={{7B0E6C52-3C1B-4C0E-9B0B-5D6C0A1F8E27}
AppName=Portway
AppVersion={#AppVersion}
AppPublisher=Portway
SourceDir=..\..
OutputDir=target\installer
OutputBaseFilename=portway-setup
DefaultDirName={autopf}\Portway
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=packaging\windows\portway.ico
UninstallDisplayIcon={app}\portway.ico
WizardStyle=modern
; StopTray ends a running tray; it has no window to ask.
CloseApplications=no

[Languages]
Name: "korean"; MessagesFile: "compiler:Languages\Korean.isl"

[Files]
Source: "target\release\portway-tray.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "target\release\portway.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "packaging\windows\portway.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Portway"; Filename: "{app}\portway-tray.exe"; IconFilename: "{app}\portway.ico"

[Run]
Filename: "{app}\portway-tray.exe"; Description: "Portway 실행"; Flags: nowait postinstall skipifsilent

[Code]
var
  AddressPage: TInputQueryWizardPage;
  FirstInstall: Boolean;

function ConfigPath: String;
begin
  Result := GetEnv('USERPROFILE') + '\.config\portway\portway.toml';
end;

function Address: String;
begin
  Result := Trim(AddressPage.Values[0]);
end;

function ValidAddress(const Value: String): Boolean;
var
  I: Integer;
begin
  Result := True;
  for I := 1 to Length(Value) do
    if Pos(Lowercase(Value[I]), 'abcdefghijklmnopqrstuvwxyz0123456789.-') = 0 then
      Result := False;
end;

procedure InitializeWizard;
begin
  AddressPage := CreateInputQueryPage(wpSelectDir, 'receiver 주소',
    '요청을 받을 맥의 Tailscale 주소를 입력하세요.',
    'IP나 이름만 입력하면 포트와 경로는 자동으로 채웁니다. ' +
    '비워 두면 처음 실행할 때 설정 파일을 열어 드립니다.');
  AddressPage.Add('Tailscale 주소 (예: 100.64.0.1)', False);
  { For a silent install: /receiver=100.64.0.1 }
  AddressPage.Values[0] := ExpandConstant('{param:receiver|}');
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := (PageID = AddressPage.ID) and FileExists(ConfigPath);
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if (CurPageID = AddressPage.ID) and not ValidAddress(Address) then
  begin
    SuppressibleMsgBox('http://나 포트 없이 IP나 이름만 입력하세요.', mbError, MB_OK, IDOK);
    Result := False;
  end;
end;

procedure StopTray;
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM portway-tray.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  { The executable stays locked for a moment after its process ends. }
  if Code = 0 then
    Sleep(1000);
end;

function Tray(const Params: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{app}\portway-tray.exe'), Params, '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  FirstInstall := not FileExists(ExpandConstant('{app}\portway-tray.exe'));
  StopTray;
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then
    exit;
  if (Address <> '') and not FileExists(ConfigPath) then
    if not Tray('--init-config "' + Address + '"') then
      SuppressibleMsgBox('설정 파일을 만들지 못했습니다. Portway를 실행하면 다시 만듭니다.', mbError, MB_OK, IDOK);
  { An update keeps what the tray menu was last set to. }
  if FirstInstall then
    if not Tray('--autostart') then
      SuppressibleMsgBox('자동 실행을 켜지 못했습니다. 트레이 메뉴에서 켜 주세요.', mbError, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep <> usUninstall then
    exit;
  StopTray;
  if not Tray('--cleanup') then
    SuppressibleMsgBox('연결을 모두 해제하지 못했습니다. .claude\settings.json, .codex\config.toml, ' +
      '사용자 환경 변수 CLOUD_CODE_URL에서 127.0.0.1 주소를 직접 지워 주세요.', mbError, MB_OK, IDOK);
end;
