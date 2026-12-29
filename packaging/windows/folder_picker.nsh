!include "FileFunc.nsh"
!include "Win\COM.nsh"

!define RTOOLS_CLSID_FileOpenDialog "{DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7}"
!define RTOOLS_IID_IFileOpenDialog "{D57C7288-D4AD-4768-BE02-9D969532D960}"
!define RTOOLS_FOS_PICKFOLDERS 0x20
!define RTOOLS_FOS_FORCEFILESYSTEM 0x40
!define RTOOLS_SIGDN_FILESYSPATH 0x80058000

; IFileOpenDialog 继承 IFileDialog 与 IModalWindow。
${NSISCOMIFACEDECL}RToolsFileDialog Show 3 (p)i
${NSISCOMIFACEDECL}RToolsFileDialog SetOptions 9 (i)i
${NSISCOMIFACEDECL}RToolsFileDialog GetOptions 10 (*i)i
${NSISCOMIFACEDECL}RToolsFileDialog SetFolder 12 (p)i
${NSISCOMIFACEDECL}RToolsFileDialog SetTitle 17 (w)i
${NSISCOMIFACEDECL}RToolsFileDialog GetResult 20 (*p)i
${NSISCOMIFACEDECL}RToolsShellItem GetDisplayName 5 (i,*p)i

; 输入 $0 路径和 $1 对话框接口。打不开指定目录时向上查找已有父目录。
Function SetInstallPickerStartFolder
    ${GetRoot} "$0" $5
    ${If} $5 == ""
        Return
    ${EndIf}
    ${If} $0 == $5
        StrCpy $0 "$5\"
    ${EndIf}
    StrLen $2 $5
    StrCpy $3 $0 1 $2
    ${If} $3 != "\"
        Return
    ${EndIf}

    find_existing:
    System::Call 'kernel32::GetFileAttributesW(w r0)i.r2'
    ${If} $2 != -1
        IntOp $3 $2 & 0x10 ; FILE_ATTRIBUTE_DIRECTORY
        ${If} $3 != 0
            System::Call 'shell32::SHCreateItemFromParsingName(w r0, p 0, g "${IID_IShellItem}", *p .r4)i.r2'
            ${If} $2 == 0
            ${AndIf} $4 P<> 0
                ${RToolsFileDialog::SetFolder} $1 '(r4).r2'
            ${EndIf}
            !insertmacro ComHlpr_SafeReleaseAndNull $4
            ${If} $2 == 0
                Return
            ${EndIf}
        ${EndIf}
    ${EndIf}
    ${If} $0 == "$5\"
        Return
    ${EndIf}
    ${GetParent} "$0" $3
    ${If} $3 == ""
    ${OrIf} $3 == $0
        Return
    ${EndIf}
    StrCpy $0 $3
    ${If} $0 == $5
        StrCpy $0 "$5\"
    ${EndIf}
    Goto find_existing
FunctionEnd

; 弹出初始目录，压回完整目录路径。取消或失败时压回 error。
Function PickInstallFolder
    Exch $0
    Push $1
    Push $2
    Push $3
    Push $4
    Push $5
    StrCpy $1 0
    StrCpy $4 0
    StrCpy $5 0
    System::Call 'ole32::CoInitializeEx(p 0, i 2)i.r2' ; COINIT_APARTMENTTHREADED
    ${If} $2 != 0
    ${AndIf} $2 != 1
        StrCpy $0 "error"
        Goto restore_registers
    ${EndIf}

    !insertmacro ComHlpr_CreateInProcInstance ${RTOOLS_CLSID_FileOpenDialog} ${RTOOLS_IID_IFileOpenDialog} r1 .r2
    ${If} $2 != 0
    ${OrIf} $1 P= 0
        Goto failed
    ${EndIf}
    ${RToolsFileDialog::GetOptions} $1 '(.r3).r2'
    ${If} $2 != 0
        Goto failed
    ${EndIf}
    IntOp $3 $3 | ${RTOOLS_FOS_PICKFOLDERS}
    IntOp $3 $3 | ${RTOOLS_FOS_FORCEFILESYSTEM}
    ${RToolsFileDialog::SetOptions} $1 '(r3).r2'
    ${If} $2 != 0
        Goto failed
    ${EndIf}
    ${RToolsFileDialog::SetTitle} $1 '("$(ChooseFolder)")'
    Call SetInstallPickerStartFolder
    StrCpy $4 0
    StrCpy $5 0
    ${RToolsFileDialog::Show} $1 '($HWNDPARENT).r2'
    ${If} $2 != 0
        Goto failed
    ${EndIf}
    ${RToolsFileDialog::GetResult} $1 '(.r4).r2'
    ${If} $2 != 0
    ${OrIf} $4 P= 0
        Goto failed
    ${EndIf}
    ${RToolsShellItem::GetDisplayName} $4 '(${RTOOLS_SIGDN_FILESYSPATH},.r5).r2'
    ${If} $2 != 0
    ${OrIf} $5 P= 0
        Goto failed
    ${EndIf}
    System::Call 'kernel32::lstrlenW(p r5)i.r2'
    ${If} $2 == 0
    ${OrIf} $2 >= ${NSIS_MAX_STRLEN}
        Goto failed
    ${EndIf}
    System::Call 'kernel32::lstrcpynW(w .r0, p r5, i ${NSIS_MAX_STRLEN})p'
    Goto cleanup

    failed:
    StrCpy $0 "error"
    cleanup:
    ${If} $5 P<> 0
        ; SIGDN_FILESYSPATH 返回的字符串由 shell 用 COM 任务分配器分配。
        System::Call 'ole32::CoTaskMemFree(p r5)'
    ${EndIf}
    !insertmacro ComHlpr_SafeRelease $4
    !insertmacro ComHlpr_SafeRelease $1
    System::Call 'ole32::CoUninitialize()'
    restore_registers:
    Pop $5
    Pop $4
    Pop $3
    Pop $2
    Pop $1
    Exch $0
FunctionEnd
