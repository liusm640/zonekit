; Inno Setup script for ZoneKit (per-user install, no admin)
#define AppName "ZoneKit"
#define AppVersion "0.3.13"
#define AppPublisher "liusm"
#define AppExe "zonekit.exe"

[Setup]
AppId={{8F2B0C1E-6C1B-4E2B-9A77-2E5F1C4B7A11}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={localappdata}\Programs\ZoneKit
DefaultGroupName=ZoneKit
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=ZoneKit-Setup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern

[Files]
Source: "..\target\release\zonekit.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\config.toml"; DestDir: "{app}"; Flags: ignoreversion onlyifdoesntexist
Source: "..\zonekit.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "install.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "uninstall.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\ZoneKit"; Filename: "{app}\zonekit.exe"
Name: "{group}\ZoneKit Settings"; Filename: "{app}\zonekit.exe"; Parameters: "--open-config"
Name: "{group}\Uninstall ZoneKit"; Filename: "{uninstallexe}"

[Run]
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\install.ps1"" -KeepConfig"; Flags: runhidden waituntilterminated; StatusMsg: "Registering ZoneKit startup tasks..."
Filename: "{app}\zonekit.exe"; Description: "Launch ZoneKit now"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\uninstall.ps1"""; Flags: runhidden waituntilterminated
