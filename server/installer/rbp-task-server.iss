; RBP task server installer, Inno Setup 6.3 or newer. Build it with build.ps1.
;
;   %LOCALAPPDATA%\Programs\RbpTaskServer  the program, replaced on an upgrade
;   %LOCALAPPDATA%\RbpTaskServer           settings, projects, flows, blocks, runs and the token:
;                                          written by the server, never touched by the installer
;
; For the current user only, so no admin rights are needed. It does not open a firewall port.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef AppNumericVersion
  #define AppNumericVersion AppVersion
#endif
#define AppName "RBP Task Server"
#define HomeFolder "{localappdata}\RbpTaskServer"
#define PowerShell "{sys}\WindowsPowerShell\v1.0\powershell.exe"
; in single quotes, so that the doubled quotes reach the sections below as they are
#define Launch '-NoProfile -ExecutionPolicy Bypass -File ""{app}\RbpTaskServer.ps1""'

[Setup]
; never reused: it is how Windows knows an upgrade from a second copy
AppId={{3E0B7C52-9B4A-4C0E-8E61-5C3B7A1D9F24}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
VersionInfoVersion={#AppNumericVersion}
DefaultDirName={localappdata}\Programs\RbpTaskServer
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\..\LICENSE.txt
OutputDir=..\target\installer
OutputBaseFilename=RbpTaskServerSetup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
; Revit needs a desktop, so this is at logon, not a service
Name: "atlogon"; Description: "Start the task server when I log on"; Flags: unchecked

[Files]
Source: "..\target\release\rbp-server.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\scripts\*.py"; DestDir: "{app}\scripts"; Flags: ignoreversion
Source: "RbpTaskServer.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "README-INSTALL.txt"; DestDir: "{app}"; Flags: ignoreversion isreadme
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{#PowerShell}"; Parameters: "{#Launch}"; WorkingDir: "{app}"; IconFilename: "{app}\rbp-server.exe"
Name: "{group}\{#AppName} settings and data"; Filename: "{#HomeFolder}"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{#PowerShell}"; Parameters: "{#Launch}"; WorkingDir: "{app}"; IconFilename: "{app}\rbp-server.exe"; Tasks: desktopicon
Name: "{userstartup}\{#AppName}"; Filename: "{#PowerShell}"; Parameters: "{#Launch} -NoBrowser"; WorkingDir: "{app}"; IconFilename: "{app}\rbp-server.exe"; Flags: runminimized; Tasks: atlogon

[Dirs]
Name: "{#HomeFolder}"; Flags: uninsneveruninstall

[Run]
Filename: "{#PowerShell}"; Parameters: "{#Launch}"; WorkingDir: "{app}"; Description: "Start the task server now"; Flags: postinstall nowait skipifsilent unchecked

[Code]
var
  LibraryPage: TInputDirWizardPage;

procedure InitializeWizard();
begin
  LibraryPage := CreateInputDirPage(wpSelectDir, 'Script library',
    'Where are the scripts the server offers?',
    'The folder which holds _tasks, e.g. Samples\Flows\Server of SampleCodeRevitBatchProcessor. ' +
    'Keep the folder offered to start without any; it can be changed later in server.json.', False, '');
  LibraryPage.Add('');
  { the page takes no empty answer }
  LibraryPage.Values[0] := ExpandConstant('{#HomeFolder}\library');
end;

{ The settings are written once, on the first start. After that the folder is not asked for. }
function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := (PageID = LibraryPage.ID) and FileExists(ExpandConstant('{#HomeFolder}\server.json'));
end;

{ Whether the installed server is running. One run from somewhere else does not count. }
function ServerIsRunning(): Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{#PowerShell}'),
    '-NoProfile -Command "if (Get-Process rbp-server -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq ''' +
    ExpandConstant('{app}\rbp-server.exe') + ''' }) { exit 3 }"', '', SW_HIDE, ewWaitUntilTerminated, Code)
    and (Code = 3);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  { stopping it here could cut off a run }
  if ServerIsRunning() then
    Result := 'The task server is running. Close its window once nothing is running in it, then try again.';
end;

function InitializeUninstall(): Boolean;
begin
  Result := not ServerIsRunning();
  if not Result then
    MsgBox('The task server is running. Close its window first.', mbError, MB_OK);
end;

function HasRbp(): Boolean;
begin
  Result := FileExists(ExpandConstant('{localappdata}\RevitBatchProcessor\BatchRvt.exe')) or
            FileExists(ExpandConstant('{commonpf64}\RevitBatchProcessor\BatchRvt.exe')) or
            FileExists(ExpandConstant('{commonpf64}\BVN\RevitBatchProcessor\BatchRvt.exe'));
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Library: String;
begin
  if CurStep <> ssPostInstall then
    Exit;
  Library := Trim(LibraryPage.Values[0]);
  if not FileExists(ExpandConstant('{#HomeFolder}\server.json')) then
    SaveStringToFile(ExpandConstant('{#HomeFolder}\library.txt'), Utf8Encode(Library), False);
  if not HasRbp() then
    SuppressibleMsgBox('Revit Batch Processor was not found. The task server needs it: install it before starting the server.',
      mbInformation, MB_OK, IDOK);
end;
