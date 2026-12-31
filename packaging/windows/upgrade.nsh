; Use the existing tray Quit path, including the check for unsaved changes.
; Called only on the install worker, after the user has confirmed all choices.
Function CloseRunningRTools
    retry:
    FindWindow $0 "ZTools.Rust.Desktop.Broker"
    ${If} $0 P= 0
        Return
    ${EndIf}

    ; Bind this request to the original process, not a name or reusable PID.
    StrCpy $1 0
    System::Call 'user32::GetWindowThreadProcessId(p r0, *i .r1)i.r2'
    ${If} $2 == 0
    ${OrIf} $1 == 0
        Goto unavailable
    ${EndIf}
    ; SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION. No termination rights.
    System::Call 'kernel32::OpenProcess(i 0x101000, i 0, i r1)p.r3'
    ${If} $3 P= 0
        Goto unavailable
    ${EndIf}
    StrCpy $4 ${NSIS_MAX_STRLEN}
    System::Call 'kernel32::QueryFullProcessImageNameW(p r3, i 0, w .r5, *i r4)i.r6'
    ${If} $6 == 0
        Goto release_failed
    ${EndIf}
    ${If} $5 != "$INSTDIR\rtools.exe"
        ${If} $PreviousInstall == ""
        ${OrIf} $5 != "$PreviousInstall\rtools.exe"
            Goto release_failed
        ${EndIf}
    ${EndIf}
    ; The HWND might have disappeared or been recycled while checking the image.
    System::Call 'user32::GetWindowThreadProcessId(p r0, *i .r6)i.r7'
    ${If} $7 == 0
    ${OrIf} $6 != $1
        Goto release_failed
    ${EndIf}
    System::Call 'user32::PostMessageW(p r0, i 16, p 0, p 0)i.r6'
    ${If} $6 == 0
        Goto release_failed
    ${EndIf}

    ; WM_CLOSE is asynchronous. Even after the broker disappears, the
    ; executable may still be in use by the shutting-down process.
    System::Call 'kernel32::WaitForSingleObject(p r3, i 12000)i.r6'
    System::Call 'kernel32::CloseHandle(p r3)'
    ${If} $6 == 0
        FindWindow $0 "ZTools.Rust.Desktop.Broker"
        ${If} $0 P= 0
            Return
        ${EndIf}
    ${EndIf}
    Goto unavailable

    release_failed:
    System::Call 'kernel32::CloseHandle(p r3)'
    unavailable:
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(AppRunning)" /SD IDCANCEL IDRETRY retry
    SetErrorLevel 1
    Abort
FunctionEnd
