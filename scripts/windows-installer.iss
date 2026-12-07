#ifndef ReleaseVersion
  #error ReleaseVersion is required
#endif
#ifndef PayloadDir
  #error PayloadDir is required
#endif
#ifndef DestinationDir
  #error DestinationDir is required
#endif

[Setup]
AppId=org.panda-note.desktop-next
AppName=Panda Note
AppVersion={#ReleaseVersion}
AppPublisher=Panda Note
DefaultDirName={localappdata}\Programs\Panda Desktop Next
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#DestinationDir}
OutputBaseFilename=PandaDesktopNext-{#ReleaseVersion}-windows-x86_64-setup
SetupIconFile={#PayloadDir}\nsh\icon.ico
UninstallDisplayIcon={app}\panda.exe
Compression=lzma2/fast
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes

[Files]
Source: "{#PayloadDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[InstallDelete]
Type: files; Name: "{app}\nsvim.exe"
Type: files; Name: "{app}\nsvim-tui.exe"

[Icons]
Name: "{userprograms}\Panda Note"; Filename: "{app}\panda.exe"; WorkingDir: "{app}"
Name: "{userprograms}\Panda Note Quick Capture"; Filename: "{app}\panda.exe"; Parameters: """panda-note://capture"""; WorkingDir: "{app}"

[Registry]
Root: HKCU; Subkey: "Software\Classes\panda-note"; ValueType: string; ValueName: ""; ValueData: "URL:Panda Note"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\panda-note"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\panda-note\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\panda.exe,0"
Root: HKCU; Subkey: "Software\Classes\panda-note\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\panda.exe"" ""%1"""

[Run]
Filename: "{app}\panda.exe"; Description: "Open Panda Note"; Flags: nowait postinstall skipifsilent
