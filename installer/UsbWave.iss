; UsbWave Windows Installer Script (Inno Setup 6)
; Compiles from repo root or installer/: ISCC.exe installer\UsbWave.iss

#define MyAppName "UsbWave"
#define MyAppVersion "1.3.0"
#define MyAppPublisher "dunkeltrolll"
#define MyAppURL "https://github.com/dunkeltrolll/UsbWave"
#define MyAppExeName "UsbWave.exe"
#define PlatformToolsURL "https://dl.google.com/android/repository/platform-tools-latest-windows.zip"

[Setup]
AppId={{8F3B6D4A-4C91-4E2A-9B3E-7A2F1C5D8E90}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
AllowNoIcons=yes
LicenseFile=..\LICENSE
OutputDir=..\dist
OutputBaseFilename=UsbWave-Setup-{#MyAppVersion}
SetupIconFile=..\server-windows\assets\icon.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName} {#MyAppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ShowLanguageDialog=auto
UsePreviousLanguage=no
CloseApplications=yes
CloseApplicationsFilter={#MyAppExeName}
RestartApplications=no
VersionInfoVersion=1.3.0.0
VersionInfoCompany={#MyAppPublisher}
VersionInfoProductName={#MyAppName}
VersionInfoDescription=UsbWave Windows Installer

[Languages]
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"
Name: "italian"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "chinesesimplified"; MessagesFile: "Languages\ChineseSimplified.isl"
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "korean"; MessagesFile: "compiler:Languages\Korean.isl"

[CustomMessages]
; --- Português (Brasil) ---
brazilianportuguese.TaskDownloadAdb=Baixar Android Platform-Tools (adb) oficial do Google
brazilianportuguese.TaskAdapterPriv=Configurar ativação automática do adaptador USB (sem UAC)
brazilianportuguese.TaskAutoStart=Iniciar minimizado na bandeja com o Windows
brazilianportuguese.RunInstallApk=Instalar o app no celular agora
brazilianportuguese.RunLaunchApp=Abrir UsbWave
brazilianportuguese.DownloadTitle=Baixando Android Platform-Tools (adb)
brazilianportuguese.DownloadDesc=Aguarde enquanto o instalador baixa o platform-tools oficial do Google...
brazilianportuguese.DownloadError=Não foi possível baixar o Android Platform-Tools (adb).%n%nMotivo: %1%n%nVerifique sua conexão com a internet ou instale o adb manualmente e adicione ao PATH. Deseja continuar a instalação mesmo sem baixar o adb?
brazilianportuguese.ExtractError=Falha ao extrair o platform-tools para a pasta do UsbWave. Verifique as permissões e tente novamente.
brazilianportuguese.UninstallConfigPrompt=Deseja apagar também as configurações salvas em %APPDATA%\UsbWave?

; --- English ---
english.TaskDownloadAdb=Download official Google Android Platform-Tools (adb)
english.TaskAdapterPriv=Configure automatic USB adapter activation (no UAC prompt)
english.TaskAutoStart=Start minimized to tray with Windows
english.RunInstallApk=Install the app on the phone now
english.RunLaunchApp=Launch UsbWave
english.DownloadTitle=Downloading Android Platform-Tools (adb)
english.DownloadDesc=Please wait while Setup downloads Google's official platform-tools...
english.DownloadError=Failed to download Android Platform-Tools (adb).%n%nReason: %1%n%nCheck your internet connection or install adb manually and add it to PATH. Continue installation without downloading adb?
english.ExtractError=Failed to extract platform-tools into the UsbWave folder. Please check permissions and try again.
english.UninstallConfigPrompt=Do you also want to remove saved settings in %APPDATA%\UsbWave?

; --- Español ---
spanish.TaskDownloadAdb=Descargar Android Platform-Tools (adb) oficial de Google
spanish.TaskAdapterPriv=Configurar activación automática del adaptador USB (sin UAC)
spanish.TaskAutoStart=Iniciar minimizado en la bandeja con Windows
spanish.RunInstallApk=Instalar la app en el teléfono ahora
spanish.RunLaunchApp=Abrir UsbWave
spanish.DownloadTitle=Descargando Android Platform-Tools (adb)
spanish.DownloadDesc=Espera mientras se descarga el platform-tools oficial de Google...
spanish.DownloadError=No se pudo descargar Android Platform-Tools (adb).%n%nMotivo: %1%n%nVerifica tu conexión a internet o instala adb manualmente en el PATH. ¿Continuar sin descargar adb?
spanish.ExtractError=Error al extraer platform-tools en la carpeta de UsbWave.
spanish.UninstallConfigPrompt=¿Deseas eliminar también la configuración guardada en %APPDATA%\UsbWave?

; --- Français ---
french.TaskDownloadAdb=Télécharger Android Platform-Tools (adb) officiel de Google
french.TaskAdapterPriv=Configurer l'activation automatique de l'adaptateur USB (sans UAC)
french.TaskAutoStart=Démarrer réduit dans la zone de notification avec Windows
french.RunInstallApk=Installer l'application sur le téléphone maintenant
french.RunLaunchApp=Ouvrir UsbWave
french.DownloadTitle=Téléchargement d'Android Platform-Tools (adb)
french.DownloadDesc=Veuillez patienter pendant le téléchargement officiel de Google...
french.DownloadError=Impossible de télécharger Android Platform-Tools (adb).%n%nRaison : %1%n%nVérifiez votre connexion Internet ou installez adb dans le PATH. Continuer sans télécharger adb ?
french.ExtractError=Échec de l'extraction de platform-tools dans le dossier UsbWave.
french.UninstallConfigPrompt=Voulez-vous également supprimer les paramètres enregistrés dans %APPDATA%\UsbWave ?

; --- Deutsch ---
german.TaskDownloadAdb=Offizielle Google Android Platform-Tools (adb) herunterladen
german.TaskAdapterPriv=Automatische USB-Adapter-Aktivierung einrichten (ohne UAC)
german.TaskAutoStart=Minimiert im Infobereich mit Windows starten
german.RunInstallApk=App jetzt auf dem Smartphone installieren
german.RunLaunchApp=UsbWave starten
german.DownloadTitle=Android Platform-Tools (adb) werden heruntergeladen
german.DownloadDesc=Bitte warten, während die offiziellen Google Platform-Tools heruntergeladen werden...
german.DownloadError=Android Platform-Tools (adb) konnten nicht heruntergeladen werden.%n%nGrund: %1%n%nInternetverbindung prüfen oder adb manuell zum PATH hinzufügen. Ohne adb-Download fortfahren?
german.ExtractError=Fehler beim Entpacken von platform-tools in den UsbWave-Ordner.
german.UninstallConfigPrompt=Möchten Sie auch die gespeicherten Einstellungen in %APPDATA%\UsbWave löschen?

; --- Italiano ---
italian.TaskDownloadAdb=Scarica Android Platform-Tools (adb) ufficiale di Google
italian.TaskAdapterPriv=Configura attivazione automatica adattatore USB (senza UAC)
italian.TaskAutoStart=Avvia ridotto nell'area di notifica con Windows
italian.RunInstallApk=Installa l'app sul telefono ora
italian.RunLaunchApp=Apri UsbWave
italian.DownloadTitle=Download di Android Platform-Tools (adb)
italian.DownloadDesc=Attendere il download ufficiale di Google platform-tools...
italian.DownloadError=Impossibile scaricare Android Platform-Tools (adb).%n%nMotivo: %1%n%nControlla la connessione Internet o aggiungi adb al PATH. Continuare senza scaricare adb?
italian.ExtractError=Impossibile estrarre platform-tools nella cartella di UsbWave.
italian.UninstallConfigPrompt=Vuoi eliminare anche le impostazioni salvate in %APPDATA%\UsbWave?

; --- Русский ---
russian.TaskDownloadAdb=Скачать официальный Google Android Platform-Tools (adb)
russian.TaskAdapterPriv=Настроить автоактивацию USB-адаптера (без UAC)
russian.TaskAutoStart=Запускать свёрнутым в трей вместе с Windows
russian.RunInstallApk=Установить приложение на телефон сейчас
russian.RunLaunchApp=Запустить UsbWave
russian.DownloadTitle=Загрузка Android Platform-Tools (adb)
russian.DownloadDesc=Подождите, идёт загрузка официального пакета Google platform-tools...
russian.DownloadError=Не удалось скачать Android Platform-Tools (adb).%n%nПричина: %1%n%nПроверьте подключение к Интернету или добавьте adb в PATH вручную. Продолжить установку без adb?
russian.ExtractError=Не удалось распаковать platform-tools в папку UsbWave.
russian.UninstallConfigPrompt=Удалить также сохранённые настройки в %APPDATA%\UsbWave?

; --- 中文 (简体) ---
chinesesimplified.TaskDownloadAdb=下载 Google 官方 Android Platform-Tools (adb)
chinesesimplified.TaskAdapterPriv=配置 USB 网卡自动启用（免 UAC 提示）
chinesesimplified.TaskAutoStart=随 Windows 启动并最小化到托盘
chinesesimplified.RunInstallApk=立即在手机上安装应用
chinesesimplified.RunLaunchApp=启动 UsbWave
chinesesimplified.DownloadTitle=正在下载 Android Platform-Tools (adb)
chinesesimplified.DownloadDesc=请稍候，正在下载 Google 官方 platform-tools...
chinesesimplified.DownloadError=无法下载 Android Platform-Tools (adb)。%n%n原因：%1%n%n请检查网络连接，或手动安装 adb 并添加到 PATH。是否跳过下载继续安装？
chinesesimplified.ExtractError=无法将 platform-tools 解压到 UsbWave 目录。
chinesesimplified.UninstallConfigPrompt=是否同时删除保存在 %APPDATA%\UsbWave 中的配置文件？

; --- 日本語 ---
japanese.TaskDownloadAdb=Google 公式 Android Platform-Tools (adb) をダウンロード
japanese.TaskAdapterPriv=USB アダプターの自動有効化を設定（UAC なし）
japanese.TaskAutoStart=Windows 起動時にトレイへ最小化して開始
japanese.RunInstallApk=今すぐスマホにアプリをインストール
japanese.RunLaunchApp=UsbWave を起動
japanese.DownloadTitle=Android Platform-Tools (adb) をダウンロード中
japanese.DownloadDesc=Google 公式 platform-tools のダウンロードをお待ちください...
japanese.DownloadError=Android Platform-Tools (adb) のダウンロードに失敗しました。%n%n理由: %1%n%nインターネット接続を確認するか、adb を手動で PATH に追加してください。ダウンロードせずに続行しますか？
japanese.ExtractError=platform-tools を UsbWave フォルダーに展開できませんでした。
japanese.UninstallConfigPrompt=%APPDATA%\UsbWave に保存された設定も削除しますか？

; --- 한국어 ---
korean.TaskDownloadAdb=Google 공식 Android Platform-Tools (adb) 다운로드
korean.TaskAdapterPriv=USB 어댑터 자동 활성화 설정 (UAC 없이)
korean.TaskAutoStart=Windows 시작 시 트레이로 최소화 실행
korean.RunInstallApk=지금 휴대폰에 앱 설치
korean.RunLaunchApp=UsbWave 실행
korean.DownloadTitle=Android Platform-Tools (adb) 다운로드 중
korean.DownloadDesc=Google 공식 platform-tools를 다운로드하는 동안 잠시 기다려 주세요...
korean.DownloadError=Android Platform-Tools (adb)를 다운로드하지 못했습니다.%n%n원인: %1%n%n인터넷 연결을 확인하거나 adb를 PATH에 수동으로 추가하세요. 다운로드 없이 계속 설치할까요?
korean.ExtractError=platform-tools를 UsbWave 폴더에 압축 해제하지 못했습니다.
korean.UninstallConfigPrompt=%APPDATA%\UsbWave에 저장된 설정도 삭제할까요?

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "downloadadb"; Description: "{cm:TaskDownloadAdb}"; Check: ShouldOfferAdbDownload
Name: "adapterpriv"; Description: "{cm:TaskAdapterPriv}"
Name: "autostart"; Description: "{cm:TaskAutoStart}"; Flags: unchecked

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "UsbWave"; ValueData: """{app}\{#MyAppExeName}"" --minimized"; Flags: uninsdeletevalue; Tasks: autostart

[Files]
Source: "..\server-windows\target\release\usbwave.exe"; DestDir: "{app}"; DestName: "{#MyAppExeName}"; Flags: ignoreversion
Source: "..\client-android\app\build\outputs\apk\debug\app-debug.apk"; DestDir: "{app}"; DestName: "UsbWave.apk"; Flags: ignoreversion
Source: "..\server-windows\setup-adapter-privilege.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\server-windows\assets\icon.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\icon.ico"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"; IconFilename: "{app}\icon.ico"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\icon.ico"; Tasks: desktopicon

[Run]
; Configure scheduled tasks for automatic USB RNDIS/NCM adapter enable/disable (no UAC at runtime)
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File ""{app}\setup-adapter-privilege.ps1"""; Flags: runhidden waituntilterminated; Tasks: adapterpriv
; Optional finish-page action: install APK on connected authorized phone
Filename: "{code:GetResolvedAdbPath}"; Parameters: "install -r ""{app}\UsbWave.apk"""; Description: "{cm:RunInstallApk}"; Flags: postinstall skipifsilent waituntilterminated; Check: HasAuthorizedAndroidDevice
; Optional finish-page action: launch UsbWave
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:RunLaunchApp}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "taskkill.exe"; Parameters: "/F /IM {#MyAppExeName}"; Flags: runhidden; RunOnceId: "KillUsbWave"
Filename: "schtasks.exe"; Parameters: "/Delete /F /TN ""UsbWave_EnableRNDIS"""; Flags: runhidden; RunOnceId: "DelTaskEnable"
Filename: "schtasks.exe"; Parameters: "/Delete /F /TN ""UsbWave_DisableRNDIS"""; Flags: runhidden; RunOnceId: "DelTaskDisable"

[UninstallDelete]
Type: filesandordirs; Name: "{app}\platform-tools"
Type: dirifempty; Name: "{app}"

[Code]
var
  DownloadPage: TDownloadWizardPage;
  AdbFoundInPath: Boolean;
  AdbDownloadedOk: Boolean;

function CheckAdbInPath(): Boolean;
var
  ResultCode: Integer;
begin
  Result := Exec('cmd.exe', '/C where adb.exe >nul 2>&1', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0);
end;

function ShouldOfferAdbDownload(): Boolean;
begin
  Result := True;
end;

function GetResolvedAdbPath(Param: String): String;
begin
  if FileExists(ExpandConstant('{app}\platform-tools\adb.exe')) then
    Result := ExpandConstant('{app}\platform-tools\adb.exe')
  else
    Result := 'adb.exe';
end;

function HasAuthorizedAndroidDevice(): Boolean;
var
  AdbExe, OutFile: String;
  Lines: TArrayOfString;
  ResultCode, I: Integer;
  Line: String;
begin
  Result := False;
  AdbExe := GetResolvedAdbPath('');
  OutFile := ExpandConstant('{tmp}\adb_devs.txt');
  DeleteFile(OutFile);
  if Exec('cmd.exe', '/C ""' + AdbExe + '" devices > "' + OutFile + '" 2>&1"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
  begin
    if LoadStringsFromFile(OutFile, Lines) then
    begin
      for I := 1 to GetArrayLength(Lines) - 1 do
      begin
        Line := Trim(Lines[I]);
        if (Pos(#9'device', Line) > 0) or (Pos(' device', Line) > 0) then
        begin
          Result := True;
          Break;
        end;
      end;
    end;
  end;
  DeleteFile(OutFile);
end;

function OnDownloadProgress(const Url, FileName: String; const Progress, ProgressMax: Int64): Boolean;
begin
  if Progress = ProgressMax then
    Log(Format('Successfully downloaded %s (%d bytes)', [FileName, Progress]));
  Result := True;
end;

procedure InitializeWizard();
begin
  AdbFoundInPath := CheckAdbInPath();
  AdbDownloadedOk := False;
  DownloadPage := CreateDownloadPage(
    CustomMessage('DownloadTitle'),
    CustomMessage('DownloadDesc'),
    @OnDownloadProgress
  );
end;

procedure CurPageChanged(CurPageID: Integer);
var
  I: Integer;
begin
  // If adb.exe is already in PATH, uncheck the download task by default so the user can skip it effortlessly
  if (CurPageID = wpSelectTasks) and AdbFoundInPath then
  begin
    for I := 0 to WizardForm.TasksList.Items.Count - 1 do
    begin
      if Pos('Platform-Tools', WizardForm.TasksList.Items[I]) > 0 then
      begin
        WizardForm.TasksList.Checked[I] := False;
        Break;
      end;
    end;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  // Ensure any running UsbWave instance is closed cleanly before overwriting files
  Exec('taskkill.exe', '/F /IM {#MyAppExeName}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := '';
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  ErrMsg: String;
begin
  Result := True;
  if (CurPageID = wpReady) and WizardIsTaskSelected('downloadadb') then
  begin
    DownloadPage.Clear;
    DownloadPage.Add('{#PlatformToolsURL}', 'platform-tools.zip', '');
    DownloadPage.Show;
    try
      try
        DownloadPage.Download;
        AdbDownloadedOk := True;
      except
        if DownloadPage.AbortedByUser then
        begin
          Log('Platform-Tools download aborted by user.');
          Result := False;
        end
        else
        begin
          ErrMsg := FmtMessage(CustomMessage('DownloadError'), [GetExceptionMessage]);
          if WizardSilent then
          begin
            Log('Silent install: platform-tools download failed: ' + GetExceptionMessage);
            AdbDownloadedOk := False;
            Result := True;
          end
          else if SuppressibleMsgBox(ErrMsg, mbError, MB_YESNO, IDNO) = IDYES then
          begin
            AdbDownloadedOk := False;
            Result := True;
          end
          else
          begin
            Result := False;
          end;
        end;
      end;
    finally
      DownloadPage.Hide;
    end;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  ZipPath, AppDir: String;
  ResultCode: Integer;
begin
  if (CurStep = ssPostInstall) and AdbDownloadedOk then
  begin
    ZipPath := ExpandConstant('{tmp}\platform-tools.zip');
    AppDir := ExpandConstant('{app}');
    if FileExists(ZipPath) then
    begin
      // Use built-in Windows tar.exe (fast, zero PowerShell overhead), fallback to PowerShell Expand-Archive
      if not (Exec('tar.exe', '-xf "' + ZipPath + '" -C "' + AppDir + '"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0)) then
      begin
        Exec(
          'powershell.exe',
          '-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command "Expand-Archive -LiteralPath ''' + ZipPath + ''' -DestinationPath ''' + AppDir + ''' -Force"',
          '',
          SW_HIDE,
          ewWaitUntilTerminated,
          ResultCode
        );
      end;
      if not FileExists(ExpandConstant('{app}\platform-tools\adb.exe')) then
      begin
        if not WizardSilent then
          MsgBox(CustomMessage('ExtractError'), mbError, MB_OK);
      end;
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  ConfigDir: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    ConfigDir := ExpandConstant('{userappdata}\UsbWave');
    if DirExists(ConfigDir) and (not UninstallSilent) then
    begin
      if MsgBox(CustomMessage('UninstallConfigPrompt'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(ConfigDir, True, True, True);
    end;
  end;
end;
