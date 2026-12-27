Unicode true
RequestExecutionLevel user
AllowSkipFiles off
SetCompressor zlib
!include "MUI2.nsh"

!define PRODUCT "ZTools Rust"
!define APP_HOME "$LOCALAPPDATA\Programs\ZTools Rust"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ZToolsRust"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define EXAMPLE "examples\ascii-uppercase"
!define MUI_ICON "${ROOT}\assets\icon.ico"
!define MUI_UNICON "${ROOT}\assets\icon.ico"

Name "${PRODUCT}"
OutFile "${SETUP}"
InstallDir "${APP_HOME}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "FileDescription" "${PRODUCT} 安装向导"
VIAddVersionKey "LegalCopyright" "ZTools contributors, GPL-3.0-only"

!define MUI_WELCOMEPAGE_TEXT "此向导会将 ${PRODUCT} ${VERSION} 安装到当前账户的以下目录。$\r$\n$\r$\n${APP_HOME}$\r$\n$\r$\n原版 ZTools 可继续使用。升级前请从托盘退出正在运行的 ${PRODUCT}。"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

; 仅允许交互安装，固定使用本产品的用户级目录。
Function .onInit
    IfSilent 0 +2
        Abort
    StrCpy $INSTDIR "${APP_HOME}"
FunctionEnd

Section "${PRODUCT}"
    SetShellVarContext current
    SetOutPath "$INSTDIR"
    File "${ROOT}\target\packed\release\ztools-rust.exe"
    File "${ROOT}\LICENSE"
    File "${ROOT}\README.md"
    SetOutPath "$INSTDIR\${EXAMPLE}"
    File "${ROOT}\crates\wasm\${EXAMPLE}\plugin.json"
    File "${ROOT}\crates\wasm\${EXAMPLE}\plugin.wasm"
    SetOutPath "$INSTDIR"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\ztools-rust.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\ztools-rust.exe"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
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
    IfFileExists "$INSTDIR\ztools-rust.exe" 0 removed
    ClearErrors
    Delete "$INSTDIR\ztools-rust.exe"
    IfErrors 0 removed
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "无法删除程序，请先从托盘退出 ${PRODUCT}。" IDRETRY retry
    Abort
    removed:
    ReadRegStr $0 HKCU "${RUN_KEY}" "ZToolsRust"
    StrCmp $0 '"$INSTDIR\ztools-rust.exe" --background' 0 +2
        DeleteRegValue HKCU "${RUN_KEY}" "ZToolsRust"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
    Delete "$SMPROGRAMS\${PRODUCT}.lnk"
    Delete "$INSTDIR\${EXAMPLE}\plugin.json"
    Delete "$INSTDIR\${EXAMPLE}\plugin.wasm"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\README.md"
    Delete "$INSTDIR\Uninstall.exe"
    ; 只移除空目录，保留用户额外放入的内容和用户资料目录。
    RMDir "$INSTDIR\${EXAMPLE}"
    RMDir "$INSTDIR\examples"
    RMDir "$INSTDIR"
SectionEnd
