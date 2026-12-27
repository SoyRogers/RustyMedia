#define AppName "RustyMedia"
#define AppVersion "2.5.0"
#define AppPublisher "RustyMedia contributors"
#define AppExeName "RustyMedia.exe"

[Setup]
AppId={{B8B4DCC7-5DA5-4A1A-9D7A-3B3C7E9C2500}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={localappdata}\Programs\RustyMedia
DefaultGroupName=RustyMedia
OutputBaseFilename=RustyMedia-2.5.0-Setup
OutputDir=installer-output
Compression=lzma2/max
SolidCompression=yes
ArchitecturesInstallIn64BitMode=x64
PrivilegesRequired=lowest
UninstallDisplayIcon={app}\RustyMedia.exe
WizardStyle=modern

[Files]
Source: "target\release\RustyMedia.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "target\release\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE-RustyFiles.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "LEEME.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "register.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "formats.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\RustyMedia"; Filename: "{app}\RustyMedia.exe"
Name: "{autodesktop}\RustyMedia"; Filename: "{app}\RustyMedia.exe"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "Crear un acceso directo en el escritorio"; Flags: unchecked

[Run]
Filename: "{app}\RustyMedia.exe"; Description: "Abrir RustyMedia"; Flags: nowait postinstall skipifsilent
