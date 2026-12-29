; NSIS 按当前用户的 Windows 显示语言查找完整 LANGID、主语言，再回退到首包。
; 不显示语言选择框，也不把上次安装的语言写入注册表。
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "TradChinese"
!insertmacro MUI_LANGUAGE "Japanese"
!insertmacro MUI_LANGUAGE "Korean"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "Spanish"

SetFont /LANG=${LANG_ENGLISH} "Segoe UI" 9
SetFont /LANG=${LANG_SIMPCHINESE} "Microsoft YaHei UI" 9
SetFont /LANG=${LANG_TRADCHINESE} "Microsoft JhengHei UI" 9
SetFont /LANG=${LANG_JAPANESE} "Yu Gothic UI" 9
SetFont /LANG=${LANG_KOREAN} "Malgun Gothic" 9
SetFont /LANG=${LANG_FRENCH} "Segoe UI" 9
SetFont /LANG=${LANG_GERMAN} "Segoe UI" 9
SetFont /LANG=${LANG_SPANISH} "Segoe UI" 9

!include "${ROOT}\packaging\windows\languages\en.nsh"
!include "${ROOT}\packaging\windows\languages\zh-CN.nsh"
!include "${ROOT}\packaging\windows\languages\zh-TW.nsh"
!include "${ROOT}\packaging\windows\languages\ja.nsh"
!include "${ROOT}\packaging\windows\languages\ko.nsh"
!include "${ROOT}\packaging\windows\languages\fr.nsh"
!include "${ROOT}\packaging\windows\languages\de.nsh"
!include "${ROOT}\packaging\windows\languages\es.nsh"

; 中文主语言号相同，仅按主语言匹配会让香港、澳门或新加坡落入错误的字形。
; 其余地区变体（例如 fr-CA、es-MX）由 NSIS 在 .onInit 后按主语言匹配。
!macro SelectSetupLanguage ID
    IntOp $LANGUAGE ${ID} & 0xffff
    IntOp $0 $LANGUAGE & 0x3ff
    ${If} $0 = 4
        ${If} $LANGUAGE = 0x0404 ; 台湾
        ${OrIf} $LANGUAGE = 0x0c04 ; 香港
        ${OrIf} $LANGUAGE = 0x1404 ; 澳门
        ${OrIf} $LANGUAGE = 0x7c04 ; zh-Hant
            StrCpy $LANGUAGE ${LANG_TRADCHINESE}
        ${Else}
            StrCpy $LANGUAGE ${LANG_SIMPCHINESE}
        ${EndIf}
    ${EndIf}
!macroend

!macro UseWindowsDisplayLanguage
    System::Call 'kernel32::GetUserDefaultUILanguage()i.r1'
    !insertmacro SelectSetupLanguage $1
!macroend
