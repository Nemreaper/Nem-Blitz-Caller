#ifndef AppVersion
  #error "AppVersion must be passed via /DAppVersion=X.Y.Z (no leading v)"
#endif
#ifndef AppVerNumeric
  #error "AppVerNumeric must be passed via /DAppVerNumeric=X.Y.Z.0"
#endif
#ifndef SourceDir
  #error "SourceDir must be passed via /DSourceDir=<absolute path>"
#endif
#ifndef OutputDir
  #error "OutputDir must be passed via /DOutputDir=<absolute path>"
#endif

[Setup]
AppId={{013622D9-6FB4-457C-A633-04AEA74F14C8}
AppName=Nem: Blitz Caller
AppVersion={#AppVersion}
AppVerName=Nem: Blitz Caller v{#AppVersion}
AppPublisher=Nemreaper
AppPublisherURL=https://github.com/Nemreaper/Nem-Blitz-Caller
AppSupportURL=https://github.com/Nemreaper/Nem-Blitz-Caller/issues
AppUpdatesURL=https://github.com/Nemreaper/Nem-Blitz-Caller/releases
DefaultDirName={localappdata}\Programs\Nem Blitz Caller
DefaultGroupName=Nem Blitz Caller
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
CloseApplicationsFilter=*.exe
RestartApplications=no
UninstallDisplayName=Nem: Blitz Caller
UninstallDisplayIcon={app}\NemBlitzCaller.exe
SetupIconFile=..\assets\icon.ico
VersionInfoCompany=Nemreaper
VersionInfoProductName=Nem: Blitz Caller
VersionInfoVersion={#AppVerNumeric}
OutputDir={#OutputDir}
OutputBaseFilename=NemBlitzCaller-v{#AppVersion}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesEnvironment=no

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\NemBlitzCaller.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\README.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Nem Blitz Caller"; Filename: "{app}\NemBlitzCaller.exe"
Name: "{autodesktop}\Nem Blitz Caller"; Filename: "{app}\NemBlitzCaller.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\NemBlitzCaller.exe"; Description: "{cm:LaunchProgram,{#StringChange('Nem: Blitz Caller', '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\NemBlitzCaller.exe.old"
Type: files; Name: "{app}\NemBlitzCaller.exe.old.*"
Type: files; Name: "{app}\NemBlitzCaller.exe.new.*"
Type: files; Name: "{app}\.nem-update-write-probe.*"
Type: dirifempty; Name: "{app}"

[Code]
function IsFileLocked(const FileName: string): Boolean;
var
  Stream: TFileStream;
begin
  Result := False;
  if not FileExists(FileName) then
    Exit;
  try
    Stream := TFileStream.Create(FileName, fmOpenReadWrite or fmShareExclusive);
    try
    finally
      Stream.Free;
    end;
  except
    Result := True;
  end;
end;

function AnyAppBinaryLocked(): Boolean;
begin
  Result := IsFileLocked(ExpandConstant('{app}\NemBlitzCaller.exe'));
end;

function InitializeUninstall(): Boolean;
begin
  Result := True;
  while AnyAppBinaryLocked() do
  begin
    if UninstallSilent then
    begin
      Result := False;
      Exit;
    end;
    if MsgBox('Nem: Blitz Caller is currently running. Please close it, then click Retry to uninstall.', mbError, MB_RETRYCANCEL) <> IDRETRY then
    begin
      Result := False;
      Exit;
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: string;
begin
  if (CurUninstallStep = usPostUninstall) and (not UninstallSilent) then
  begin
    DataDir := ExpandConstant('{localappdata}\NemBlitzCaller');
    if DirExists(DataDir) then
    begin
      if MsgBox('Also remove saved settings and local data in:' + #13#10 + DataDir + #13#10#13#10 + 'Choose No to keep your data if you plan to reinstall or use the portable ZIP.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(DataDir, True, True, True);
    end;
  end;
end;
