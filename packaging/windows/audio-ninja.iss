; SPDX-License-Identifier: Apache-2.0
;
; The Windows installer, made by scripts/build-windows-installer.sh with Inno Setup.
; It installs for one person, so Windows doesn't ask for an administrator: the app in a
; window, the daemon, which starts when they sign in, and the two other programs.

[Setup]
AppId=io.github.mr-u0b0dy.audioninja
AppName=Audio Ninja
AppVersion={#Version}
AppVerName=Audio Ninja {#Version}
AppPublisher=Audio Ninja Contributors
AppPublisherURL=https://mr-u0b0dy.github.io/audio-ninja/
AppSupportURL=https://github.com/mr-u0b0dy/audio-ninja/issues
VersionInfoVersion={#NumericVersion}
OutputBaseFilename={#Name}
OutputDir={#Out}
SourceDir={#Files}
SetupIconFile={#Root}\crates\gui\icons\icon.ico
UninstallDisplayIcon={app}\audio-ninja-gui.exe
UninstallDisplayName=Audio Ninja
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
DefaultDirName={autopf}\Audio Ninja
DisableProgramGroupPage=yes
DisableDirPage=yes
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
ChangesEnvironment=yes
; PrepareToInstall below stops what runs.
CloseApplications=no

[Files]
Source: "*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Audio Ninja"; Filename: "{app}\audio-ninja-gui.exe"

[Registry]
; People can turn this off under Settings > Apps > Startup, and an update keeps that.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Audio Ninja"; ValueData: """{app}\audio-ninja-gui.exe"" --start-daemon"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\audio-ninja-gui.exe"; Parameters: "--start-daemon"; Flags: nowait; Check: DaemonShouldRun
Filename: "{app}\audio-ninja-gui.exe"; Description: "Open Audio Ninja"; Flags: nowait postinstall skipifsilent

[Code]
var
  Update, DaemonRan: Boolean;

{ Without administrator rights this reaches only the person's own programs. }
function Stop(Name: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM ' + Name, '', SW_HIDE,
    ewWaitUntilTerminated, Code) and (Code = 0);
end;

function StopAll: Boolean;
begin
  Stop('audio-ninja-gui.exe');
  Stop('audio-ninja-speaker.exe');
  Stop('audio-ninja.exe');
  Result := Stop('audio-ninja-daemon.exe');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Update := FileExists(ExpandConstant('{app}\audio-ninja-daemon.exe'));
  DaemonRan := StopAll;
  Result := '';
end;

{ Whoever stopped it before an update keeps it stopped. }
function DaemonShouldRun: Boolean;
begin
  Result := DaemonRan or not Update;
end;

{ Adds the programs to the person's Path, or takes them out. RegQueryStringValue leaves
  %NAMES% in it as they are. }
procedure ChangePath(Add: Boolean);
var
  Path, Ours, Rest, Part: String;
  At: Integer;
begin
  Ours := ExpandConstant('{app}');
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Path) then
  begin
    if RegValueExists(HKCU, 'Environment', 'Path') then Exit;
    Path := '';
  end;
  Rest := '';
  while Path <> '' do
  begin
    At := Pos(';', Path);
    if At = 0 then At := Length(Path) + 1;
    Part := Copy(Path, 1, At - 1);
    Delete(Path, 1, At);
    if (Part <> '') and (CompareText(Part, Ours) <> 0) then
    begin
      if Rest <> '' then Rest := Rest + ';';
      Rest := Rest + Part;
    end;
  end;
  if Add then
  begin
    if Rest <> '' then Rest := Rest + ';';
    Rest := Rest + Ours;
  end;
  RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Rest);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then ChangePath(True);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    StopAll;
    ChangePath(False);
  end;
end;
