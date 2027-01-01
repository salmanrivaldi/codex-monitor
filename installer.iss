#ifndef AppBinary
  #error "Pass /DAppBinary=path-to-codex-taskbar.exe"
#endif

[Setup]
AppId={{2A3C96EB-78FB-4EF1-B3D3-F4589A09F1E9}
AppName=Codex Monitor
SetupIconFile=codex-monitor.ico
AppVersion=0.6.13
DefaultDirName={localappdata}\Programs\Codex Taskbar
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\codex-monitor.ico
OutputDir=..
OutputBaseFilename=Codex-Monitor-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Tasks]
Name: "startup"; Description: "Start Codex Monitor when I sign in"; Flags: unchecked

[Files]
Source: "{#AppBinary}"; DestDir: "{app}"; Flags: ignoreversion
Source: "codex-monitor.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Codex Monitor"; Filename: "{app}\codex-monitor.exe"; IconFilename: "{app}\codex-monitor.ico"
Name: "{userprograms}\Codex Monitor Settings"; Filename: "{app}\codex-monitor.exe"; Parameters: "--settings"; IconFilename: "{app}\codex-monitor.ico"
Name: "{userstartup}\Codex Monitor"; Filename: "{app}\codex-monitor.exe"; IconFilename: "{app}\codex-monitor.ico"; Tasks: startup

[InstallDelete]
Type: files; Name: "{userprograms}\Codex Taskbar.lnk"
Type: files; Name: "{userprograms}\Codex Taskbar Settings.lnk"
Type: files; Name: "{app}\codex-taskbar.exe"

[Run]
Filename: "{app}\codex-monitor.exe"; Description: "Launch Codex Monitor"; Flags: nowait postinstall skipifsilent
