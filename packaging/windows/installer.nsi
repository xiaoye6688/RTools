Unicode true
RequestExecutionLevel user
AllowSkipFiles off
SetCompressor lzma
ManifestDPIAware true
!include "MUI2.nsh"
!include "nsDialogs.nsh"
!include "Util.nsh"
!include "WordFunc.nsh"
!include "FileFunc.nsh"

!define PRODUCT "RTools"
!define APP_HOME "$LOCALAPPDATA\Programs\RTools"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\RTools"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define EXAMPLE "examples\ascii-uppercase"
!define MUI_ICON "${ROOT}\assets\icon.ico"
!define MUI_UNICON "${ROOT}\assets\icon.ico"
!define LINK "$DESKTOP\RTools.lnk"

!define SETUP_SURFACE "FFFFFF"
!define SETUP_TEXT "1D1830"
!define SETUP_MUTED "544D65"
!define SETUP_HEADER "2D204C"
!define SETUP_HEADER_TEXT "EEE6FF"
!define SETUP_NOTE "F2EDFA"
!define SETUP_CONTENT_WIDTH 290u

Var ActionTitle
Var ActionText
Var VersionText
Var SetupHint
Var DesktopOption
Var LaunchOption
Var AddShortcut
Var LaunchAfter
Var LogoHandle
Var TitleFont
Var SectionFont
Var SetupHighContrast
Var PathEdit
Var PreviousInstall
Var StagedApp

!include "${ROOT}\packaging\windows\folder_picker.nsh"
!include "${ROOT}\packaging\windows\location.nsh"

!macro SetupColors CONTROL FOREGROUND BACKGROUND
    ${If} $SetupHighContrast != 1
        SetCtlColors ${CONTROL} "${FOREGROUND}" "${BACKGROUND}"
    ${EndIf}
!macroend

Name "${PRODUCT}"
Caption "$(SetupCaption)"
BrandingText "RTools ${VERSION}  ·  Windows ${ARCH}"
InstallButtonText "$ActionText"
OutFile "${SETUP}"
InstallDir "${APP_HOME}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "FileDescription" "${PRODUCT} Setup"
VIAddVersionKey "LegalCopyright" "RTools and upstream contributors, GPL-3.0-only"

; 直接在首页确认选项，沿用系统按钮、键盘导航和进度页。
!define MUI_CUSTOMFUNCTION_GUIINIT InitSetupText
!define MUI_CUSTOMFUNCTION_UNGUIINIT un.CheckInstallLocation
!insertmacro MUI_PAGE_INIT
!insertmacro MUI_PAGE_FUNCTION_FULLWINDOW
Page custom SetupPage ConfirmSetup
!define MUI_PAGE_HEADER_SUBTEXT "$(Copying)"
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT "$(FinishHint)"
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_HEADER_SUBTEXT "$(UninstallSubtitle)"
!define MUI_UNCONFIRMPAGE_TEXT_TOP "$(UninstallPrompt)"
!define MUI_UNCONFIRMPAGE_TEXT_LOCATION "$(AppLocation)"
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!include "${ROOT}\packaging\windows\languages.nsh"
!include "${ROOT}\packaging\windows\upgrade.nsh"

; 仅允许交互安装。重装时预填已登记的目录。
Function .onInit
    IfSilent 0 +2
        Abort
    !insertmacro UseWindowsDisplayLanguage
    StrCpy $INSTDIR "${APP_HOME}"
    Call LoadPreviousInstall
    ${If} $PreviousInstall != ""
        StrCpy $INSTDIR $PreviousInstall
    ${EndIf}
FunctionEnd

; NSIS 在 .onInit 返回后才切换语言，GUI 初始化时再展开本地化文案。
Function InitSetupText
    StrCpy $ActionTitle "$(InstallTitle)"
    StrCpy $ActionText "$(InstallButton)"
    StrCpy $VersionText "${VERSION}   ·   Windows ${ARCH}"
    StrCpy $SetupHint "$(InstallHint)"
    ${If} ${FileExists} "$INSTDIR\rtools.exe"
        StrCpy $ActionTitle "$(ReinstallTitle)"
        StrCpy $ActionText "$(ReinstallButton)"
        StrCpy $SetupHint "$(ReinstallHint)"
        ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "DisplayVersion"
        ${If} $0 != ""
        ${AndIf} $0 != "${VERSION}"
            StrCpy $VersionText "$0  →  $VersionText"
            ${VersionCompare} "$0" "${VERSION}" $1
            ${If} $1 == 1
                StrCpy $ActionTitle "$(DowngradeTitle)"
                StrCpy $ActionText "$(DowngradeButton)"
                StrCpy $SetupHint "$(DowngradeHint)"
            ${Else}
                StrCpy $ActionTitle "$(UpdateTitle)"
                StrCpy $ActionText "$(UpdateButton)"
            ${EndIf}
        ${EndIf}
    ${EndIf}
FunctionEnd

Function SetupPage
    ; 使用向导的完整页面和对话框单位，跟随 Windows 字体与缩放比例。
    nsDialogs::Create 1044
    Pop $0
    ${If} $0 == error
        MessageBox MB_ICONSTOP "$(SetupPageFailed)"
        SetErrorLevel 1
        Quit
    ${EndIf}
    StrCpy $SetupHighContrast 0
    ${If} ${IsHighContrastModeActive}
        StrCpy $SetupHighContrast 1
    ${EndIf}
    !insertmacro SetupColors $0 "" "${SETUP_SURFACE}"
    CreateFont $TitleFont "$(^Font)" 19 700
    CreateFont $SectionFont "$(^Font)" 9 700
    Call DrawSetupHeader
    Call DrawSetupOptions
    Call muiPageLoadFullWindow
    nsDialogs::Show
    Call muiPageUnloadFullWindow
    ${NSD_FreeIcon} $LogoHandle
    System::Call 'gdi32::DeleteObject(p $TitleFont)'
    System::Call 'gdi32::DeleteObject(p $SectionFont)'
FunctionEnd

Function DrawSetupHeader
    ; 用同一个 DPI 换算方形图标的宽高，避免对话框单位的横纵差异造成拉伸。
    nsDialogs::CreateControl STATIC ${DEFAULT_STYLES}|${SS_ICON}|${SS_CENTERIMAGE} 0 20u 15u 34u 30u ""
    Pop $1
    !insertmacro SetupColors $1 "" "${SETUP_HEADER}"
    StrCpy $2 0
    System::Call 'user32::GetDpiForWindow(p r1)i.r2'
    ${If} $2 > 0
        System::Call 'kernel32::MulDiv(i 48, i r2, i 96)i.r2'
        System::Call 'kernel32::GetModuleHandleW(p 0)p.r3'
        System::Call 'user32::LoadImageW(p r3, p 103, i ${IMAGE_ICON}, i r2, i r2, i 0)p.s'
        Pop $LogoHandle
        SendMessage $1 ${STM_SETICON} $LogoHandle 0
    ${Else}
        ${NSD_SetIconFromInstaller} $1 $LogoHandle
    ${EndIf}
    ${NSD_CreateLabel} 64u 10u 237u 26u "$ActionTitle"
    Pop $1
    SendMessage $1 ${WM_SETFONT} $TitleFont 0
    !insertmacro SetupColors $1 "FFFFFF" "${SETUP_HEADER}"
    ${NSD_CreateLabel} 65u 39u 236u 15u "$VersionText"
    Pop $1
    !insertmacro SetupColors $1 "${SETUP_HEADER_TEXT}" "${SETUP_HEADER}"
    ${If} $SetupHighContrast != 1
        nsDialogs::CreateControl STATIC ${DEFAULT_STYLES} 0 0 0 100% 60u ""
        Pop $1
        SetCtlColors $1 "${SETUP_HEADER}" "${SETUP_HEADER}"
        ; HWND_BOTTOM 与 SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE。
        System::Call 'user32::SetWindowPos(p r1, p 1, i 0, i 0, i 0, i 0, i 0x13)'
    ${EndIf}
FunctionEnd

Function DrawSetupOptions
    ${NSD_CreateLabel} 20u 70u 135u 13u "$(InstallFolder)"
    Pop $1
    SendMessage $1 ${WM_SETFONT} $SectionFont 0
    !insertmacro SetupColors $1 "${SETUP_TEXT}" "${SETUP_SURFACE}"
    nsDialogs::CreateControl STATIC ${DEFAULT_STYLES}|${SS_RIGHT} 0 159u 70u 151u 13u "$(CurrentUser)"
    Pop $1
    !insertmacro SetupColors $1 "${SETUP_MUTED}" "${SETUP_SURFACE}"
    ${NSD_CreateText} 20u 86u 229u 15u "$INSTDIR"
    Pop $PathEdit
    !insertmacro SetupColors $PathEdit "${SETUP_TEXT}" "F8F7FB"
    ${NSD_CreateButton} 254u 85u 56u 17u "$(Browse)"
    Pop $1
    ${NSD_OnClick} $1 BrowseInstallDirectory

    ${NSD_CreateLabel} 20u 111u ${SETUP_CONTENT_WIDTH} 13u "$(Options)"
    Pop $1
    SendMessage $1 ${WM_SETFONT} $SectionFont 0
    !insertmacro SetupColors $1 "${SETUP_TEXT}" "${SETUP_SURFACE}"
    ${NSD_CreateCheckBox} 20u 126u ${SETUP_CONTENT_WIDTH} 16u "$(DesktopLink)"
    Pop $DesktopOption
    !insertmacro SetupColors $DesktopOption "${SETUP_TEXT}" "${SETUP_SURFACE}"
    ${If} ${FileExists} "${LINK}"
        ${NSD_SetText} $DesktopOption "$(KeepDesktopLink)"
        ${NSD_Check} $DesktopOption
        EnableWindow $DesktopOption 0
    ${EndIf}
    ${NSD_CreateCheckBox} 20u 143u ${SETUP_CONTENT_WIDTH} 16u "$(LaunchRTools)"
    Pop $LaunchOption
    !insertmacro SetupColors $LaunchOption "${SETUP_TEXT}" "${SETUP_SURFACE}"
    ${NSD_Check} $LaunchOption

    ; 允许较长的语言提示换行。
    ${NSD_CreateLabel} 20u 164u ${SETUP_CONTENT_WIDTH} 23u "$SetupHint"
    Pop $1
    !insertmacro SetupColors $1 "${SETUP_HEADER}" "${SETUP_NOTE}"
FunctionEnd

Function ConfirmSetup
    Call ReadInstallDirectory
    ${If} $PreviousInstall != ""
    ${AndIf} $PreviousInstall != $INSTDIR
        MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "$(ConfirmMove)" IDYES +2
        Abort
    ${EndIf}
    ${NSD_GetState} $DesktopOption $AddShortcut
    ${NSD_GetState} $LaunchOption $LaunchAfter
FunctionEnd

Function .onInstFailed
    ${If} $StagedApp != ""
        Delete "$StagedApp"
    ${EndIf}
FunctionEnd

Function .onInstSuccess
    ${If} $LaunchAfter == ${BST_CHECKED}
        ClearErrors
        Exec '"$INSTDIR\rtools.exe"'
        ${If} ${Errors}
            MessageBox MB_ICONINFORMATION "$(LaunchFailed)"
        ${EndIf}
    ${EndIf}
FunctionEnd

Section "${PRODUCT}"
    SetShellVarContext current
    ClearErrors
    SetOutPath "$INSTDIR"
    ${If} ${Errors}
        MessageBox MB_ICONSTOP "$(CreateFolderFailed)"
        SetErrorLevel 1
        Abort
    ${EndIf}
    ; 先确认目录可写并解压主程序。用户取消向导或解压失败时，当前程序仍可正常运行。
    ClearErrors
    GetTempFileName $StagedApp "$INSTDIR"
    ${If} ${Errors}
        MessageBox MB_ICONSTOP "$(CreateFolderFailed)"
        SetErrorLevel 1
        Abort
    ${EndIf}
    File /oname=$StagedApp "${BINARY}"
    Call CloseRunningRTools
    replace_app:
    ; 在安装目录原子替换主程序。若文件被短暂占用，允许重试。
    System::Call 'kernel32::MoveFileExW(w "$StagedApp", w "$INSTDIR\rtools.exe", i 0x9)i.r0'
    ${If} $0 == 0
        MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(ReplaceFailed)" IDRETRY replace_app
        SetErrorLevel 1
        Abort
    ${EndIf}
    StrCpy $StagedApp ""
    File "${ROOT}\LICENSE"
    File "${ROOT}\assets\tools\PHOSPHOR-LICENSE.txt"
    File "${ROOT}\README.md"
    SetOutPath "$INSTDIR\${EXAMPLE}"
    File "${ROOT}\crates\wasm\${EXAMPLE}\plugin.json"
    File "${ROOT}\crates\wasm\${EXAMPLE}\plugin.wasm"
    SetOutPath "$INSTDIR"
    ClearErrors
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    ${If} ${Errors}
        MessageBox MB_ICONSTOP "$(WriteUninstallerFailed)"
        SetErrorLevel 1
        Abort
    ${EndIf}
    Call RetirePreviousUninstaller
    CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\rtools.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\rtools.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
    Call UpdateDesktopShortcut
    Call RetirePreviousExecutable
    ${If} $LaunchAfter == ${BST_CHECKED}
        SetAutoClose true
    ${EndIf}
SectionEnd

Function un.onInit
    IfSilent 0 +2
        Abort
    !insertmacro UseWindowsDisplayLanguage
FunctionEnd

Function un.CheckInstallLocation
    ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
    ${If} $0 == ""
    ${OrIf} $INSTDIR != $0
        MessageBox MB_ICONSTOP "$(WrongLocation)"
        SetErrorLevel 1
        Quit
    ${EndIf}
FunctionEnd

Section "Uninstall"
    SetShellVarContext current
    ; 如果主程序仍在运行，让用户先退出，不能留下仅部分卸载的程序。
    retry:
    IfFileExists "$INSTDIR\rtools.exe" 0 removed
    ClearErrors
    Delete "$INSTDIR\rtools.exe"
    IfErrors 0 removed
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(DeleteAppFailed)" IDRETRY retry
    Abort
    removed:
    ReadRegStr $0 HKCU "${RUN_KEY}" "RTools"
    StrCmp $0 '"$INSTDIR\rtools.exe" --background' 0 +2
        DeleteRegValue HKCU "${RUN_KEY}" "RTools"
    ; 仅删除本安装程序创建且之后没有被替换或修改的快捷方式。
    ReadRegStr $2 HKCU "${UNINSTALL_KEY}" "DesktopLinkTime"
    ${If} $2 != ""
    ${AndIf} ${FileExists} "${LINK}"
        ClearErrors
        GetFileTime "${LINK}" $0 $1
        ${IfNot} ${Errors}
        ${AndIf} $2 == "$0-$1"
            Delete "${LINK}"
        ${EndIf}
    ${EndIf}
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
    Delete "$SMPROGRAMS\${PRODUCT}.lnk"
    !insertmacro RemoveInstallFiles "$INSTDIR"
    RMDir "$INSTDIR"
SectionEnd
