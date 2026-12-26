; Build with build-installer.ps1. Keep this identifier stable across upgrades.
[Setup]
AppId=huaxiaojilzg.Disland
AppName=Disland
AppVersion={#AppVersion}
AppPublisher=huaxiaojilzg
AppPublisherURL=https://github.com/huaxiaojilzg/Disland
AppSupportURL=https://github.com/huaxiaojilzg/Disland/issues
AppUpdatesURL=https://github.com/huaxiaojilzg/Disland/releases/latest
VersionInfoVersion={#AppVersion}.0
VersionInfoDescription=Disland Setup
VersionInfoProductName=Disland
SetupArchitecture=x64
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Disland
DisableProgramGroupPage=yes
SetupIconFile=..\ui\disland.ico
UninstallDisplayIcon={app}\disland.exe
WizardStyle=modern dynamic
ShowLanguageDialog=yes
Compression=lzma2
SolidCompression=yes
SetupMutex=Local\huaxiaojilzg.Disland.Setup
CloseApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zhCN"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"

[CustomMessages]
en.WebView=Disland needs Microsoft Edge WebView2 Runtime. Install the Evergreen Runtime, then run setup again.%n%nOpen the Microsoft download page?
zhCN.WebView=Disland 需要 Microsoft Edge WebView2 运行时。请先安装常青版运行时，再重新运行安装程序。%n%n现在打开微软下载页吗？
en.Busy=Cannot update the program file. Exit Disland from the system tray and check that the installation folder is writable.
zhCN.Busy=无法修改程序文件。请先从系统托盘退出 Disland，并确认安装目录可写。
en.Newer=A newer version of Disland is already installed. Uninstall it before installing this version.
zhCN.Newer=当前目录已安装较新版本的 Disland。如需回退，请先卸载已有版本。

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Disland"; Filename: "{app}\disland.exe"
Name: "{userdesktop}\Disland"; Filename: "{app}\disland.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\disland.exe"; Description: "{cm:LaunchProgram,Disland}"; Flags: nowait postinstall skipifsilent

[Code]
function HasWebView(Root: Integer): Boolean;
var
  Version: String;
begin
  Result := RegQueryStringValue(Root,
    'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
    'pv', Version) and (Version <> '') and (Version <> '0.0.0.0');
end;

function InitializeSetup: Boolean;
var
  ErrorCode: Integer;
begin
  Result := HasWebView(HKLM32) or HasWebView(HKCU);
  if not Result then begin
    Log('WebView2 Runtime not detected');
    if not WizardSilent then
      if MsgBox(CustomMessage('WebView'), mbConfirmation, MB_YESNO) = IDYES then
        ShellExec('open', 'https://developer.microsoft.com/microsoft-edge/webview2/#download',
          '', '', SW_SHOWNORMAL, ewNoWait, ErrorCode);
  end;
end;

// Test the exact executable without truncating it or stopping any other copy.
function ProgramBusy: Boolean;
var
  Path: String;
  Stream: TFileStream;
begin
  Result := False;
  Path := ExpandConstant('{app}\disland.exe');
  if not FileExists(Path) then Exit;
  try
    Stream := TFileStream.Create(Path, fmOpenWrite or fmShareDenyNone);
    Stream.Free;
  except
    Result := True;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Existing: Int64;
begin
  Result := '';
  if ProgramBusy then
    Result := CustomMessage('Busy')
  else if GetPackedVersion(ExpandConstant('{app}\disland.exe'), Existing) then
    if ComparePackedVersion(Existing, PackVersionComponents({#StringChange(AppVersion, ".", ",")}, 0)) > 0 then
      Result := CustomMessage('Newer');
end;

function InitializeUninstall: Boolean;
begin
  Result := not ProgramBusy;
  if not Result then
    SuppressibleMsgBox(CustomMessage('Busy'), mbError, MB_OK, IDOK);
end;
