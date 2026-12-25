#define AppName "FrameGen Manager-Next"
#define AppVersion "2.7.5"
#define AppPublisher "FrameGen"
#define AppExeName "FrameGen-Manager-Next.exe"

[Setup]
AppId={{B7E7F3B6-6C3E-4F7A-9E0B-6F6B2C6D0D61}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableDirPage=no
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\artifacts\installer-electron\releases
OutputBaseFilename=FrameGenManagerNext-{#AppVersion}-win-Setup
SetupIconFile=..\ui-electron\renderer\app.ico
UninstallDisplayIcon={app}\{#AppExeName}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UseSetupLdr=x64
CloseApplications=yes
SetupLogging=yes
AppMutex=Local\FrameGenManagerNext.App
ShowLanguageDialog=no
LanguageDetectionMethod=uilanguage

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinesesimplified"; MessagesFile: "Languages\ChineseSimplified.isl"

[CustomMessages]
english.UninstallDataPrompt=Also delete the game library, deployment backups, settings, cache and logs?%n%nIf you choose No, the data folder is kept so deployed game files can still be restored later.
chinesesimplified.UninstallDataPrompt=是否同时删除游戏库、部署备份、设置、缓存和日志？%n%n选择“否”会保留数据文件夹，之后仍可用本软件还原已部署的游戏文件。
english.AppRunning=FrameGen Manager-Next is still running (old builds use FrameGenManager-Next.exe).%n%nClose it completely in Task Manager before installing. If the app was started as administrator, run this installer as administrator too.
chinesesimplified.AppRunning=检测到 FrameGen Manager-Next 正在运行（旧版进程名为 FrameGenManager-Next.exe）。%n%n请先在任务管理器结束对应进程再安装。如果程序是以管理员身份运行的，请右键安装程序选择“以管理员身份运行”。
english.DirNotWritable=The installation folder cannot be written:%n%n%1%n%nClose any program using it, run this installer as administrator, or choose another folder.
chinesesimplified.DirNotWritable=无法写入安装目录：%n%n%1%n%n请关闭占用该目录的程序、以管理员身份运行安装程序，或选择其他安装目录。
english.FileNotWritable=This file cannot be replaced:%n%n%1%n%nClose the program using it, or run this installer as administrator.
chinesesimplified.FileNotWritable=无法替换此文件：%n%n%1%n%n请关闭占用该文件的程序，或以管理员身份运行安装程序。

[Files]
Source: "..\ui-electron\dist\FrameGen-Manager-Next\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs restartreplace; Excludes: "userdata\*,portable.flag"

; The C# 2.x payload is removed after a successful install (see [Code]);
; nothing is deleted before [Files], so a failed upgrade leaves the
; existing installation intact.

[UninstallDelete]
Type: filesandordirs; Name: "{app}\logs"
; `{app}\userdata` and `{app}\data` are intentionally omitted here and handled
; only after explicit user confirmation in `CurUninstallStepChanged`.
; Electron stores Chromium profile data outside our FGM_DATA_DIR.
Type: filesandordirs; Name: "{userappdata}\FrameGen Manager-Next"
Type: filesandordirs; Name: "{userappdata}\framegen-manager-next-ui"
Type: filesandordirs; Name: "{userappdata}\FrameGen-Manager-Next"
; Update installers staged in %TEMP% are disposable. `{%TEMP}` resolves to the
; user's TEMP environment variable; `{tmp}` points at the uninstaller's own
; temporary folder and would miss the staged update directory.
Type: filesandordirs; Name: "{%TEMP}\FrameGen-Manager-Next"

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; Silent updates must reopen the app after the installer finishes.
Filename: "{app}\{#AppExeName}"; Flags: nowait; Check: WizardSilent

[Code]
function SetFileAttributes(FileName: String; Attributes: Cardinal): Boolean;
  external 'SetFileAttributesW@kernel32.dll stdcall';
function FgmCreateFile(FileName: String; DesiredAccess, ShareMode: Cardinal;
  SecurityAttributes: THandle; CreationDisposition, FlagsAndAttributes: Cardinal;
  TemplateFile: THandle): THandle;
  external 'CreateFileW@kernel32.dll stdcall';
function FgmCloseHandle(Handle: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

const
  ReadOnlyAttribute = $00000001;
  DirectoryAttribute = $00000010;
  DeleteAccess = $00010000;
  ShareAll = $00000007;
  OpenExisting = 3;
  NormalAttributes = $00000080;
  InvalidHandle = -1;

function ClearReadOnlyAttributes(const Directory: String): Integer;
var
  FindRec: TFindRec;
  Entry: String;
begin
  Result := 0;
  if not FindFirst(AddBackslash(Directory) + '*', FindRec) then
    Exit;
  try
    repeat
      if (FindRec.Name <> '.') and (FindRec.Name <> '..')
        and (CompareText(FindRec.Name, 'userdata') <> 0)
        and (CompareText(FindRec.Name, 'logs') <> 0) then
      begin
        Entry := AddBackslash(Directory) + FindRec.Name;
        if (FindRec.Attributes and DirectoryAttribute) <> 0 then
          Result := Result + ClearReadOnlyAttributes(Entry)
        else if (FindRec.Attributes and ReadOnlyAttribute) <> 0 then
        begin
          if SetFileAttributes(Entry, FindRec.Attributes and not ReadOnlyAttribute) then
            Result := Result + 1;
        end;
      end;
    until not FindNext(FindRec);
  finally
    FindClose(FindRec);
  end;
end;

function IsImageRunning(const ImageName: String): Boolean;
var
  ResultCode: Integer;
begin
  Result := Exec(ExpandConstant('{cmd}'),
    '/c tasklist /FI "IMAGENAME eq ' + ImageName + '" /NH | find /I "' + ImageName + '" >nul',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0);
end;

function IsAppRunning: Boolean;
begin
  Result := IsImageRunning('FrameGen-Manager-Next.exe')
    or IsImageRunning('FrameGenManager-Next.exe');
end;

function CanWriteDirectory(const Directory: String): Boolean;
var
  Probe: String;
  Renamed: String;
  Stream: TFileStream;
begin
  Result := False;
  Probe := AddBackslash(Directory) + '.fgm-write-probe.tmp';
  Renamed := Probe + '.moved';
  try
    Stream := TFileStream.Create(Probe, fmCreate);
    Stream.Free;
    Result := RenameFile(Probe, Renamed) and DeleteFile(Renamed);
  except
    Result := False;
  end;
  DeleteFile(Probe);
  DeleteFile(Renamed);
end;

function FirstUnwritableFile(const Directory: String): String;
var
  FindRec: TFindRec;
  Entry: String;
  Handle: THandle;
begin
  Result := '';
  if not FindFirst(AddBackslash(Directory) + '*', FindRec) then
    Exit;
  try
    repeat
      if (FindRec.Name <> '.') and (FindRec.Name <> '..')
        and (CompareText(FindRec.Name, 'userdata') <> 0)
        and (CompareText(FindRec.Name, 'logs') <> 0) then
      begin
        Entry := AddBackslash(Directory) + FindRec.Name;
        if (FindRec.Attributes and DirectoryAttribute) <> 0 then
        begin
          Result := FirstUnwritableFile(Entry);
          if Result <> '' then
            Break;
        end
        else
        begin
          // MoveFile needs DELETE access on the existing file. A write-open
          // succeeds for files that are still locked against renaming.
          Handle := FgmCreateFile(Entry, DeleteAccess, ShareAll, 0,
            OpenExisting, NormalAttributes, 0);
          if Handle = InvalidHandle then
          begin
            Result := Entry;
            Break;
          end;
          FgmCloseHandle(Handle);
        end;
      end;
    until not FindNext(FindRec);
  finally
    FindClose(FindRec);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Target: String;
  Cleared: Integer;
  Blocked: String;
  AppRunning: Boolean;
begin
  NeedsRestart := False;
  Target := WizardDirValue;
  Cleared := ClearReadOnlyAttributes(Target);
  if Cleared > 0 then
    Log(Format('Cleared the read-only attribute on %d file(s) under %s', [Cleared, Target]));
  AppRunning := IsAppRunning;
  if AppRunning then
  begin
    Log('FrameGen-Manager-Next is running during installation');
    if not WizardSilent then
    begin
      Result := CustomMessage('AppRunning');
      Exit;
    end;
  end;
  if not DirExists(Target) then
  begin
    if not ForceDirectories(Target) then
    begin
      Result := FmtMessage(CustomMessage('DirNotWritable'), [Target]);
      Exit;
    end;
  end;
  if not CanWriteDirectory(Target) then
  begin
    Result := FmtMessage(CustomMessage('DirNotWritable'), [Target]);
    Exit;
  end;
  // A silent update starts while the old process may still be shutting down;
  // let Restart Manager close it instead of failing a transient file probe.
  if not AppRunning then
  begin
    Blocked := FirstUnwritableFile(Target);
    if Blocked <> '' then
    begin
      Result := FmtMessage(CustomMessage('FileNotWritable'), [Blocked]);
      Exit;
    end;
  end;
  Result := '';
end;

procedure DeleteOldCSharpPayload;
var
  Target: String;
begin
  Target := WizardDirValue;
  Log('Removing obsolete C# payload after a successful install');
  DeleteFile(AddBackslash(Target) + 'portable.flag');
  DeleteFile(AddBackslash(Target) + 'FrameGenManager-Next.exe');
  DeleteFile(AddBackslash(Target) + 'FrameGenManager-Next.pdb');
  DeleteFile(AddBackslash(Target) + 'install-manifest.txt');
  DeleteFile(AddBackslash(Target) + 'fgm-next.exe');
  DeleteFile(AddBackslash(Target) + 'fgm-next.deps.json');
  DeleteFile(AddBackslash(Target) + 'fgm-next.runtimeconfig.json');
  DeleteFile(AddBackslash(Target) + 'fgm-next-elevated.exe');
  DeleteFile(AddBackslash(Target) + 'fgm-next-elevated.deps.json');
  DeleteFile(AddBackslash(Target) + 'fgm-next-elevated.runtimeconfig.json');
  DelTree(AddBackslash(Target) + 'WebAssets', True, True, True);
  DelTree(AddBackslash(Target) + 'Assets', True, True, True);
  DelTree(AddBackslash(Target) + 'runtimes', True, True, True);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    DeleteOldCSharpPayload;
end;

procedure RemoveInstallDirectory;
var
  ResultCode: Integer;
  AppDir: String;
begin
  // Setup cannot remove its own folder while unins000.exe is still running.
  // A detached shell retries after the uninstaller exits; plain rmdir only
  // removes the folder when it is empty, so unrelated user files are kept.
  AppDir := ExpandConstant('{app}');
  Exec(ExpandConstant('{cmd}'),
    '/c "ping -n 4 127.0.0.1 >nul & rmdir "' + AppDir + '"'
      + ' & if exist "' + AppDir + '" (ping -n 3 127.0.0.1 >nul & rmdir "'
      + AppDir + '")"',
    '', SW_HIDE, ewNoWait, ResultCode);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir, AppUserdata, AppData: String;
  ResultCode: Integer;
begin
  // Close both the Electron build and the frozen C# process before the
  // uninstaller starts deleting files; otherwise Windows reports locked files
  // and leaves a partial installation behind.
  if CurUninstallStep = usUninstall then
  begin
    Exec(ExpandConstant('{sys}\taskkill.exe'),
      '/F /T /IM FrameGen-Manager-Next.exe', '', SW_HIDE,
      ewWaitUntilTerminated, ResultCode);
    Exec(ExpandConstant('{sys}\taskkill.exe'),
      '/F /T /IM FrameGenManager-Next.exe', '', SW_HIDE,
      ewWaitUntilTerminated, ResultCode);
  end;

  if CurUninstallStep <> usPostUninstall then
    Exit;
  DataDir := ExpandConstant('{localappdata}\FrameGen-Manager-Next');
  AppUserdata := ExpandConstant('{app}\userdata');
  AppData := ExpandConstant('{app}\data');
  // Silent uninstalls keep user data: deleting deployment backups without an
  // explicit answer would make already deployed game files impossible to restore.
  if (DirExists(DataDir) or DirExists(AppUserdata) or DirExists(AppData)) and not UninstallSilent then
  begin
    if MsgBox(ExpandConstant('{cm:UninstallDataPrompt}') + #13#10 + #13#10 + DataDir,
              mbConfirmation, MB_YESNO) = IDYES then
    begin
      if DirExists(DataDir) then DelTree(DataDir, True, True, True);
      if DirExists(AppUserdata) then DelTree(AppUserdata, True, True, True);
      if DirExists(AppData) then DelTree(AppData, True, True, True);
    end;
  end;
  RemoveInstallDirectory;
end;
