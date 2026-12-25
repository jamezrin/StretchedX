; The installer for Windows, made with Inno Setup 6. package.sh calls it with the version.
;
; It installs for one person and without administrator rights, because the app replaces its own
; program when it updates itself. That also keeps this simple: Windows asks for nothing.

#ifndef Version
  #error Call this through package.sh, which gives the version
#endif

[Setup]
; Never change this. It is how an installer finds the copy that is there already, and how
; src/system/installation.rs finds its entry.
AppId=com.jamezrin.stretchedx
AppName=Stretched X
AppVersion={#Version}
AppVerName=Stretched X
AppPublisher=Stretched X contributors
AppPublisherURL=https://github.com/jamezrin/StretchedX
AppSupportURL=https://github.com/jamezrin/StretchedX/issues
VersionInfoVersion={#Version}
UninstallDisplayName=Stretched X
UninstallDisplayIcon={app}\stretchedx.exe
PrivilegesRequired=lowest
DefaultDirName={autopf}\Stretched X
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; The app holds this while it runs. It has to be quit by hand, because only then does it put the
; desktop back first. So Windows must not close it for us.
AppMutex=com.jamezrin.stretchedx.running
CloseApplications=no
SourceDir=..\..
OutputDir=dist
OutputBaseFilename=stretchedx-{#Version}-windows-x64-setup
SetupIconFile=assets\icon.ico
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "target\release\stretchedx.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "THIRD-PARTY-LICENCES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Stretched X"; Filename: "{app}\stretchedx.exe"
Name: "{autodesktop}\Stretched X"; Filename: "{app}\stretchedx.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\stretchedx.exe"; Description: "{cm:LaunchProgram,Stretched X}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; What an update can leave next to the program, see src/update/exchange.rs.
Type: files; Name: "{app}\stretchedx.exe.part"
Type: files; Name: "{app}\stretchedx.exe.new"
Type: files; Name: "{app}\stretchedx.exe.old"

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  RunName = 'Stretched X';

{ Starting at sign-in ends with the program, unless the entry is for a copy somewhere else. The name
  is the one in src/system/autostart.rs. }
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Command: String;
begin
  if (Step = usUninstall) and RegQueryStringValue(HKCU, RunKey, RunName, Command) then
    if Pos(Lowercase(ExpandConstant('"{app}\stretchedx.exe"')), Lowercase(Command)) = 1 then
      RegDeleteValue(HKCU, RunKey, RunName);
end;
