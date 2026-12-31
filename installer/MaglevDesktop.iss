; Inno Setup script for Maglev Desktop.
; Build with: powershell -File scripts\build-installer.ps1
; (stages dist\Maglev Desktop first, then compiles this script with ISCC).

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

#define AppName "Maglev Desktop"
#define AppExe "maglev-desktop.exe"
#define AppPublisher "Maglev Desktop contributors"
#define AppURL "https://github.com/studycore345-cloud/maglev-desktop"

[Setup]
; A fixed application id lets a newer installer upgrade the same installation.
AppId={{BBAF9AAB-7F79-4D62-91B4-572147A84EDF}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}
AppUpdatesURL={#AppURL}
VersionInfoVersion={#AppVersion}.0
VersionInfoProductName={#AppName}
VersionInfoProductVersion={#AppVersion}
VersionInfoDescription={#AppName} Setup
VersionInfoCompany={#AppPublisher}
VersionInfoCopyright=GPL-3.0-or-later. Inspired by Maglev by Kaos599.
; Per-user install by default (no UAC prompt): %LOCALAPPDATA%\Programs\Maglev Desktop.
; Administrators can pass /ALLUSERS on the command line for a machine-wide install.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename=Maglev-Desktop-Setup-{#AppVersion}
SetupIconFile=..\assets\brand\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
LicenseFile=..\LICENSE
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes
SetupLogging=yes
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "magnet"; Description: "Open magnet links with {#AppName}"; GroupDescription: "Windows integration:"; Flags: unchecked

[Files]
Source: "..\dist\Maglev Desktop\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; Comment: "Download videos, files, magnets, torrents and RSS feeds"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon; Comment: "Download videos, files, magnets, torrents and RSS feeds"

[Registry]
; Register the executable under App Paths (HKCU) so Win+R, the Start menu and Windows Search
; resolve "maglev-desktop.exe" or "maglev-desktop" to this installation.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#AppExe}"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExe}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#AppExe}"; ValueType: string; ValueName: "Path"; ValueData: "{app}"; Flags: uninsdeletekey

; Optional (unchecked by default): open magnet: links with Maglev Desktop.
; Inno logs the previous values, so uninstalling restores whatever handler was there before.
Root: HKCU; Subkey: "Software\Classes\magnet"; ValueType: string; ValueName: ""; ValueData: "URL:Magnet link"; Tasks: magnet; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\magnet"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""; Tasks: magnet; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\magnet"; ValueType: string; ValueName: "FriendlyTypeName"; ValueData: "Magnet link"; Tasks: magnet; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\magnet\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExe},0"; Tasks: magnet; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\magnet\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""; Tasks: magnet; Flags: uninsdeletekeyifempty

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
