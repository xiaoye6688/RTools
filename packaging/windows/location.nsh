; 只移除安装器写入的文件。目录内的其他文件和用户数据不会被遍历。
!macro RemoveInstallFiles DIRECTORY
    Delete "${DIRECTORY}\${EXAMPLE}\plugin.json"
    Delete "${DIRECTORY}\${EXAMPLE}\plugin.wasm"
    Delete "${DIRECTORY}\LICENSE"
    Delete "${DIRECTORY}\PHOSPHOR-LICENSE.txt"
    Delete "${DIRECTORY}\README.md"
    Delete "${DIRECTORY}\Uninstall.exe"
    RMDir "${DIRECTORY}\${EXAMPLE}"
    RMDir "${DIRECTORY}\examples"
!macroend

; $0 传入及返回路径。空结果表示不是有父目录的绝对路径。
Function NormalizeInstallDirectory
    ${GetRoot} "$0" $1
    StrLen $2 $1
    StrCpy $3 $0 1 $2
    ${If} $1 == ""
    ${OrIf} $3 != "\"
        Goto invalid_directory
    ${EndIf}
    StrCpy $3 $0 4
    ${If} $3 == "\\.\"
        Goto invalid_directory
    ${EndIf}
    System::Call 'shlwapi::StrPBrkW(w r0, w "<>?*|")p.r3'
    ${If} $3 P<> 0
        Goto invalid_directory
    ${EndIf}
    StrCpy $3 $0 "" $2
    System::Call 'shlwapi::StrPBrkW(w r3, w ":")p.r3'
    ${If} $3 P<> 0
        Goto invalid_directory
    ${EndIf}
    System::Call 'kernel32::GetFullPathNameW(w r0, i ${NSIS_MAX_STRLEN}, w .r0, p 0)i.r1'
    ${If} $1 == 0
    ${OrIf} $1 >= ${NSIS_MAX_STRLEN}
        Goto invalid_directory
    ${EndIf}
    ${GetRoot} "$0" $1
    ${If} $0 == "$1\"
    ${OrIf} $0 == $1
        Goto invalid_directory
    ${EndIf}
    StrCpy $2 $0 1 -1
    ${If} $2 == "\"
        StrCpy $0 $0 -1
    ${EndIf}
    System::Call 'kernel32::GetDriveTypeW(w "$1\")i.r2'
    ${If} $2 > 1
        Return
    ${EndIf}
    invalid_directory:
    StrCpy $0 ""
FunctionEnd

Function LoadPreviousInstall
    ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
    ReadRegStr $1 HKCU "${UNINSTALL_KEY}" "UninstallString"
    ${If} $0 != ""
    ${AndIf} $1 == '"$0\Uninstall.exe"'
        Call NormalizeInstallDirectory
        StrCpy $PreviousInstall $0
    ${EndIf}
FunctionEnd

Function BrowseInstallDirectory
    Pop $0
    ${NSD_GetText} $PathEdit $0
    Push $0
    Call PickInstallFolder
    Pop $0
    ${If} $0 != "error"
    ${AndIf} $0 != ""
        Call AddInstallFolder
        ${NSD_SetText} $PathEdit "$0"
    ${EndIf}
FunctionEnd

; 浏览选中的是上级目录。已有产品目录或当前安装位置可以直接使用。
Function AddInstallFolder
    StrCpy $1 $0 1 -1
    ${If} $1 == "\"
        StrCpy $0 $0 -1
    ${EndIf}
    ${If} $0 == $PreviousInstall
        Return
    ${EndIf}
    ${GetRoot} "$0" $1
    ${GetFileName} "$0" $2
    ${If} $0 == $1
    ${OrIf} $2 != "${PRODUCT}"
        StrCpy $0 "$0\${PRODUCT}"
    ${EndIf}
FunctionEnd

Function ReadInstallDirectory
    ${NSD_GetText} $PathEdit $0
    Call NormalizeInstallDirectory
    ${If} $0 == ""
        MessageBox MB_ICONEXCLAMATION "$(InvalidPath)"
        ${NSD_SetFocus} $PathEdit
        Abort
    ${EndIf}
    System::Call 'kernel32::GetFileAttributesW(w r0)i.r1 ?e'
    Pop $2
    ${If} $1 == -1
        ${If} $2 != 2
        ${AndIf} $2 != 3
            MessageBox MB_ICONEXCLAMATION "$(PathDenied)"
            ${NSD_SetFocus} $PathEdit
            Abort
        ${EndIf}
    ${Else}
        IntOp $1 $1 & 0x10
        ${If} $1 == 0
            MessageBox MB_ICONEXCLAMATION "$(PathIsFile)"
            ${NSD_SetFocus} $PathEdit
            Abort
        ${EndIf}
        ${If} $0 != $PreviousInstall
            Call RequireEmptyInstallDirectory
        ${EndIf}
    ${EndIf}
    StrCpy $INSTDIR $0
    ${NSD_SetText} $PathEdit "$INSTDIR"
FunctionEnd

Function RequireEmptyInstallDirectory
    ClearErrors
    FindFirst $1 $2 "$0\*"
    IfErrors unreadable_directory
    loop:
        ${If} $2 != "."
        ${AndIf} $2 != ".."
            FindClose $1
            MessageBox MB_ICONEXCLAMATION "$(FolderNotEmpty)"
            ${NSD_SetFocus} $PathEdit
            Abort
        ${EndIf}
        FindNext $1 $2
        IfErrors empty_directory loop
    empty_directory:
    FindClose $1
    ClearErrors
    Return
    unreadable_directory:
    MessageBox MB_ICONEXCLAMATION "$(FolderUnreadable)"
    ${NSD_SetFocus} $PathEdit
    Abort
FunctionEnd

Function RetirePreviousUninstaller
    ${If} $PreviousInstall == ""
    ${OrIf} $PreviousInstall == $INSTDIR
        Return
    ${EndIf}
    ; 旧版卸载程序没有登记路径校验，先退役它，再切换系统中的卸载入口。
    ${If} ${FileExists} "$PreviousInstall\Uninstall.exe"
        ClearErrors
        Delete "$PreviousInstall\Uninstall.exe"
        ${If} ${Errors}
            SetOutPath "$TEMP"
            Delete "$INSTDIR\rtools.exe"
            !insertmacro RemoveInstallFiles "$INSTDIR"
            RMDir "$INSTDIR"
            MessageBox MB_ICONSTOP "$(RetireFailed)"
            SetErrorLevel 1
            Abort
        ${EndIf}
    ${EndIf}
FunctionEnd

Function RetirePreviousExecutable
    ${If} $PreviousInstall == ""
    ${OrIf} $PreviousInstall == $INSTDIR
        Return
    ${EndIf}
    ReadRegStr $0 HKCU "${RUN_KEY}" "RTools"
    ${If} $0 == '"$PreviousInstall\rtools.exe" --background'
        WriteRegStr HKCU "${RUN_KEY}" "RTools" '"$INSTDIR\rtools.exe" --background'
    ${EndIf}
    ${If} ${FileExists} "$PreviousInstall\rtools.exe"
        ClearErrors
        Delete "$PreviousInstall\rtools.exe"
        ${If} ${Errors}
            MessageBox MB_ICONINFORMATION "$(OldAppInUse)"
        ${EndIf}
    ${EndIf}
FunctionEnd

Function UpdateDesktopShortcut
    ${If} ${FileExists} "${LINK}"
        ${If} $PreviousInstall == ""
        ${OrIf} $PreviousInstall == $INSTDIR
            Return
        ${EndIf}
        ReadRegStr $2 HKCU "${UNINSTALL_KEY}" "DesktopLinkTime"
        ClearErrors
        GetFileTime "${LINK}" $0 $1
        ${If} ${Errors}
        ${OrIf} $2 != "$0-$1"
            Return
        ${EndIf}
    ${ElseIf} $AddShortcut != ${BST_CHECKED}
        Return
    ${EndIf}
    ClearErrors
    CreateShortcut "${LINK}" "$INSTDIR\rtools.exe"
    ${If} ${Errors}
        MessageBox MB_ICONINFORMATION "$(UpdateLinkFailed)"
    ${Else}
        GetFileTime "${LINK}" $0 $1
        ${IfNot} ${Errors}
            WriteRegStr HKCU "${UNINSTALL_KEY}" "DesktopLinkTime" "$0-$1"
        ${EndIf}
    ${EndIf}
FunctionEnd
