Unicode true
RequestExecutionLevel user
AllowSkipFiles off
SetCompressor zlib
ManifestDPIAware true
SetFont "Microsoft YaHei UI" 9
!include "MUI2.nsh"
!include "nsDialogs.nsh"
!include "WordFunc.nsh"

!define PRODUCT "RTools"
!define APP_HOME "$LOCALAPPDATA\Programs\RTools"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\RTools"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define EXAMPLE "examples\ascii-uppercase"
!define MUI_ICON "${ROOT}\assets\icon.ico"
!define MUI_UNICON "${ROOT}\assets\icon.ico"
!define MUI_TEXTCOLOR "242338"
!define LINK "$DESKTOP\RTools.lnk"

Var ActionText
Var VersionText
Var SetupHint
Var DesktopOption
Var LaunchOption
Var AddShortcut
Var LaunchAfter
Var LogoHandle
Var TitleFont

Name "${PRODUCT}"
Caption "RTools 安装程序"
BrandingText "RTools ${VERSION}  ·  Windows ${ARCH}"
InstallButtonText "$ActionText(&I)"
OutFile "${SETUP}"
InstallDir "${APP_HOME}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "FileDescription" "${PRODUCT} 安装向导"
VIAddVersionKey "LegalCopyright" "RTools and ZTools contributors, GPL-3.0-only"

; 直接在首页确认选项，沿用系统按钮、键盘导航和进度页。
!insertmacro MUI_PAGE_INIT
!insertmacro MUI_PAGE_FUNCTION_FULLWINDOW
Page custom SetupPage ConfirmSetup
!define MUI_PAGE_HEADER_TEXT "正在$ActionText RTools"
!define MUI_PAGE_HEADER_SUBTEXT "正在复制应用文件并创建快捷方式。"
!define MUI_INSTFILESPAGE_FINISHHEADER_TEXT "$ActionText完成"
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT "从开始菜单打开 RTools，双击 Alt 唤起快捷搜索。"
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_HEADER_TEXT "卸载 RTools"
!define MUI_PAGE_HEADER_SUBTEXT "将移除当前账户中的应用和安装程序创建的快捷方式。"
!define MUI_UNCONFIRMPAGE_TEXT_TOP "设置、插件和个人数据会保留。请先右键点击系统托盘中的 RTools 图标，选择「退出 RTools」。"
!define MUI_UNCONFIRMPAGE_TEXT_LOCATION "应用位置"
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

; 仅允许交互安装，固定使用本产品的用户级目录。
Function .onInit
    IfSilent 0 +2
        Abort
    StrCpy $INSTDIR "${APP_HOME}"
    StrCpy $ActionText "安装"
    StrCpy $VersionText "${VERSION}   ·   Windows ${ARCH}"
    StrCpy $SetupHint "安装后双击 Alt 唤起快捷搜索，也可以从开始菜单打开 RTools。"
    ${If} ${FileExists} "$INSTDIR\rtools.exe"
        StrCpy $ActionText "重新安装"
        StrCpy $SetupHint "将保留设置和插件。请先从系统托盘退出正在运行的 RTools。"
        ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "DisplayVersion"
        ${If} $0 != ""
        ${AndIf} $0 != "${VERSION}"
            StrCpy $VersionText "$0  →  $VersionText"
            ${VersionCompare} "$0" "${VERSION}" $1
            ${If} $1 == 1
                StrCpy $ActionText "安装旧版"
                StrCpy $SetupHint "当前版本较新。继续将替换为旧版，请先从系统托盘退出 RTools。"
            ${Else}
                StrCpy $ActionText "更新"
            ${EndIf}
        ${EndIf}
    ${EndIf}
FunctionEnd

Function SetupPage
    ; 使用向导的完整页面和对话框单位，跟随 Windows 字体与缩放比例。
    nsDialogs::Create 1044
    Pop $0
    ${If} $0 == error
        MessageBox MB_ICONSTOP "无法显示安装选项，请重新打开安装程序。"
        SetErrorLevel 1
        Quit
    ${EndIf}
    SetCtlColors $0 "" "FFFFFF"
    ${NSD_CreateIcon} 13u 10u 46u 39u ""
    Pop $1
    LoadAndSetImage /EXERESOURCE /RESIZETOFITHEIGHT $1 ${IMAGE_ICON} 0 103 $LogoHandle
    ${NSD_CreateLabel} 65u 13u 232u 19u "$ActionText RTools"
    Pop $1
    CreateFont $TitleFont "Microsoft YaHei UI" 15 700
    SendMessage $1 ${WM_SETFONT} $TitleFont 0
    SetCtlColors $1 "242338" "FFFFFF"
    ${NSD_CreateLabel} 66u 35u 232u 13u "$VersionText"
    Pop $1
    SetCtlColors $1 "6040C8" "FFFFFF"

    ${NSD_CreateHLine} 19u 58u 279u 1u ""
    Pop $1
    ${NSD_CreateLabel} 19u 69u 279u 13u "安装位置    ·    仅当前用户"
    Pop $1
    SetCtlColors $1 "505069" "FFFFFF"
    ; 路径可以选中、滚动和复制，始终写入产品专用目录。
    ${NSD_CreateText} 19u 85u 279u 16u "$INSTDIR"
    Pop $1
    SendMessage $1 ${EM_SETREADONLY} 1 0
    SetCtlColors $1 "242338" "F5F5FA"

    ${NSD_CreateCheckBox} 19u 115u 139u 15u "创建桌面快捷方式(&D)"
    Pop $DesktopOption
    SetCtlColors $DesktopOption "242338" "FFFFFF"
    ${If} ${FileExists} "${LINK}"
        ${NSD_SetText} $DesktopOption "保留现有桌面快捷方式"
        ${NSD_Check} $DesktopOption
        EnableWindow $DesktopOption 0
    ${EndIf}
    ${NSD_CreateCheckBox} 163u 115u 135u 15u "完成后打开 RTools(&R)"
    Pop $LaunchOption
    SetCtlColors $LaunchOption "242338" "FFFFFF"
    ${NSD_Check} $LaunchOption
    ${NSD_CreateLabel} 19u 149u 279u 32u "$SetupHint"
    Pop $1
    SetCtlColors $1 "575770" "FFFFFF"
    Call muiPageLoadFullWindow
    nsDialogs::Show
    Call muiPageUnloadFullWindow
    ${NSD_FreeIcon} $LogoHandle
    System::Call 'gdi32::DeleteObject(p $TitleFont)'
FunctionEnd

Function ConfirmSetup
    ; 与桌面端的单实例窗口一致。只提示退出，不结束进程或丢弃未保存的数据。
    retry:
    FindWindow $0 "ZTools.Rust.Desktop.Broker"
    ${If} $0 P<> 0
        MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "RTools 仍在运行。$\r$\n请右键点击系统托盘中的 RTools 图标，选择「退出 RTools」，然后重试。" IDRETRY retry
        Abort
    ${EndIf}
    ${NSD_GetState} $DesktopOption $AddShortcut
    ${NSD_GetState} $LaunchOption $LaunchAfter
FunctionEnd

Function .onInstSuccess
    ${If} $LaunchAfter == ${BST_CHECKED}
        ClearErrors
        Exec '"$INSTDIR\rtools.exe"'
        ${If} ${Errors}
            MessageBox MB_ICONINFORMATION "安装已完成。请从开始菜单打开 RTools。"
        ${EndIf}
    ${EndIf}
FunctionEnd

Section "${PRODUCT}"
    SetShellVarContext current
    SetOutPath "$INSTDIR"
    File "${BINARY}"
    File "${ROOT}\LICENSE"
    File "${ROOT}\assets\tools\PHOSPHOR-LICENSE.txt"
    File "${ROOT}\README.md"
    SetOutPath "$INSTDIR\${EXAMPLE}"
    File "${ROOT}\crates\wasm\${EXAMPLE}\plugin.json"
    File "${ROOT}\crates\wasm\${EXAMPLE}\plugin.wasm"
    SetOutPath "$INSTDIR"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\rtools.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\rtools.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
    ${If} $AddShortcut == ${BST_CHECKED}
    ${AndIfNot} ${FileExists} "${LINK}"
        ClearErrors
        CreateShortcut "${LINK}" "$INSTDIR\rtools.exe"
        ${If} ${Errors}
            MessageBox MB_ICONINFORMATION "未能创建桌面快捷方式，仍可从开始菜单打开 RTools。"
        ${Else}
            GetFileTime "${LINK}" $0 $1
            ${IfNot} ${Errors}
                WriteRegStr HKCU "${UNINSTALL_KEY}" "DesktopLinkTime" "$0-$1"
            ${EndIf}
        ${EndIf}
    ${EndIf}
    ${If} $LaunchAfter == ${BST_CHECKED}
        SetAutoClose true
    ${EndIf}
SectionEnd

Function un.onInit
    IfSilent 0 +2
        Abort
    StrCmp $INSTDIR "${APP_HOME}" +2
        Abort
FunctionEnd

Section "Uninstall"
    SetShellVarContext current
    ; 如果主程序仍在运行，让用户先退出，不能留下仅部分卸载的程序。
    retry:
    IfFileExists "$INSTDIR\rtools.exe" 0 removed
    ClearErrors
    Delete "$INSTDIR\rtools.exe"
    IfErrors 0 removed
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "无法删除程序，请先从托盘退出 ${PRODUCT}。" IDRETRY retry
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
    Delete "$INSTDIR\${EXAMPLE}\plugin.json"
    Delete "$INSTDIR\${EXAMPLE}\plugin.wasm"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\PHOSPHOR-LICENSE.txt"
    Delete "$INSTDIR\README.md"
    Delete "$INSTDIR\Uninstall.exe"
    ; 只移除空目录，保留用户额外放入的内容和用户资料目录。
    RMDir "$INSTDIR\${EXAMPLE}"
    RMDir "$INSTDIR\examples"
    RMDir "$INSTDIR"
SectionEnd
