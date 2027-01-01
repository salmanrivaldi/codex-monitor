#ifndef AppBinary
  #error "Pass /DAppBinary=path-to-codex-taskbar.exe"
#endif

[Setup]
AppId={{2A3C96EB-78FB-4EF1-B3D3-F4589A09F1E9}
AppName=Codex Taskbar
AppVersion=0.4.0
DefaultDirName={localappdata}\Programs\Codex Taskbar
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\codex-taskbar.exe
OutputDir=..
OutputBaseFilename=Codex-Taskbar-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Tasks]
Name: "startup"; Description: "Start Codex Taskbar when I sign in"; Flags: unchecked

[Files]
Source: "{#AppBinary}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Codex Taskbar"; Filename: "{app}\codex-taskbar.exe"
Name: "{userprograms}\Codex Taskbar Settings"; Filename: "{app}\codex-taskbar.exe"; Parameters: "--settings"
Name: "{userstartup}\Codex Taskbar"; Filename: "{app}\codex-taskbar.exe"; Tasks: startup

[InstallDelete]
Type: files; Name: "{userprograms}\Pengaturan Codex Taskbar.lnk"

[Run]
Filename: "{app}\codex-taskbar.exe"; Description: "Launch Codex Taskbar"; Flags: nowait postinstall skipifsilent
