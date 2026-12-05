; Pixel Neon Taskbar installer (Inno Setup 6). Mel & Ada.
; Build first: cargo build --release in app\ (the exe and pnt_tap.dll)
; Then, from the repository root: ISCC.exe installer\PixelNeonTaskbar.iss
; Output: dist\PixelNeonTaskbar-Setup-<version>.exe

#define AppName "Pixel Neon Taskbar"
#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif
#define AppExe "pixel-neon-taskbar.exe"
#define Build "..\app\target\release"

[Setup]
AppId={{B4E2C7A1-9D36-4F58-8A0B-6C1E7F3D52A9}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Mel & Ada
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
; Program Files demande l'administrateur ; l'app, elle, tourne ensuite sans
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename=PixelNeonTaskbar-Setup-{#AppVersion}
SetupIconFile=..\app\assets\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; Pas de Restart Manager : il fermerait l'Explorateur (il porte pnt_tap.dll) et cacherait l'app pres de
; l'horloge au lieu de la fermer. On la ferme nous-memes avec --quitter, qui remet la barre de Windows.
CloseApplications=no

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
french.StartWithWindows=Lancer Pixel Neon Taskbar avec Windows (cachée près de l'horloge)
english.StartWithWindows=Start Pixel Neon Taskbar with Windows (hidden near the clock)
french.StartupGroup=Démarrage
english.StartupGroup=Startup

[Tasks]
Name: "autostart"; Description: "{cm:StartWithWindows}"; GroupDescription: "{cm:StartupGroup}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Build}\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
; L'Explorateur peut tenir l'ancienne piece : elle se remplace au prochain redemarrage si besoin
Source: "{#Build}\pnt_tap.dll"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\THIRD-PARTY-NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
; La tache planifiee est celle de l'app (comme sa case), creee pour l'utilisateur et non pour l'administrateur
Filename: "{app}\{#AppExe}"; Parameters: "--autostart-on"; Flags: runhidden waituntilterminated runasoriginaluser; Tasks: autostart
Filename: "{sys}\schtasks.exe"; Parameters: "/Delete /TN ""{#AppName}"" /F"; Flags: runhidden waituntilterminated; Check: not WizardIsTaskSelected('autostart')
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent runasoriginaluser

[UninstallRun]
; D'abord remettre la barre de Windows, puis retirer la tache de demarrage
Filename: "{app}\{#AppExe}"; Parameters: "--quitter"; Flags: runhidden waituntilterminated; RunOnceId: "Quit"
Filename: "{sys}\schtasks.exe"; Parameters: "/Delete /TN ""{#AppName}"" /F"; Flags: runhidden; RunOnceId: "RemoveTask"

; The user's settings (%LOCALAPPDATA%\PixelNeonTaskbar) are kept

[Code]
// Une copie qui tourne (installee ou de developpement) : on la ferme proprement avant de copier
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Rc: Integer;
begin
  Result := '';
  ExtractTemporaryFile('{#AppExe}');
  Exec(ExpandConstant('{tmp}\{#AppExe}'), '--quitter', '', SW_HIDE, ewWaitUntilTerminated, Rc);
end;
