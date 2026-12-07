; Windows installer for Inkpad, built by the release workflow with Inno Setup.
; Not tested on a real Windows machine yet.
; iscc /DAppVersion=0.1.2 /Finkpad-v0.1.2-windows-x86_64-setup packaging\windows\inkpad.iss

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{6B1E2C4A-8F3D-4E5A-9C7B-2D1F0E3A4B5C}
AppName=Inkpad
AppVersion={#AppVersion}
AppPublisher=ScaveRace
AppPublisherURL=https://github.com/ScaveRace/inkpad
AppUpdatesURL=https://github.com/ScaveRace/inkpad/releases
DefaultDirName={autopf}\Inkpad
DefaultGroupName=Inkpad
DisableProgramGroupPage=yes
; installs for the current user without admin rights, admins can choose all users
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=..\..\out
OutputBaseFilename=inkpad-setup
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\inkpad.exe
LicenseFile=..\..\LICENSE
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "..\..\target\release\inkpad.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Inkpad"; Filename: "{app}\inkpad.exe"
Name: "{autodesktop}\Inkpad"; Filename: "{app}\inkpad.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\inkpad.exe"; Description: "Start Inkpad"; Flags: nowait postinstall skipifsilent
