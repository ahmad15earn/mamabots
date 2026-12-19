; Inno Setup script. Built by GitHub Actions with /DAppVersion=x.y.z
#ifndef AppVersion
#define AppVersion "0.0.0-dev"
#endif

[Setup]
AppName=MamaBots
AppVersion={#AppVersion}
AppPublisher=MamaBots
DefaultDirName={autopf}\MamaBots
DefaultGroupName=MamaBots
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename=MamaBots-Setup
Compression=lzma2
SolidCompression=yes
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
UninstallDisplayIcon={app}\mamabots.exe
WizardStyle=modern

[Tasks]
Name: "autostart"; Description: "Start MamaBots when I sign in to Windows"; Flags: unchecked

[Files]
Source: "..\target\release\mamabots.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\brain_out\mamabots_brain.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion isreadme

[Icons]
Name: "{group}\MamaBots"; Filename: "{app}\mamabots.exe"
Name: "{group}\Uninstall MamaBots"; Filename: "{uninstallexe}"
Name: "{userstartup}\MamaBots"; Filename: "{app}\mamabots.exe"; Tasks: autostart

[Run]
Filename: "{app}\mamabots.exe"; Description: "Launch MamaBots"; Flags: nowait postinstall skipifsilent
