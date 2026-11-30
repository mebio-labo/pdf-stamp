Unicode true
SetCompressor zlib
Name "PDF Stamp"
InstallDir ""
OutFile "../../build/distribution/pdf-stamp-${VERSION}-windows-x64-${SCOPE}-setup.exe"

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "nsDialogs.nsh"
!include "x64.nsh"
!include "generated\files.nsh"

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\PDF Stamp"

!if "${SCOPE}" == "user"
  RequestExecutionLevel user
  !define SCOPE_ROOT HKCU
  !define OTHER_ROOT HKLM
  !define DEFAULT_DIR "$LOCALAPPDATA\Programs\PDF Stamp"
  !define SHELL_CONTEXT current
  !define MUI_FINISHPAGE_RUN "$INSTDIR\PdfStamp.exe"
  !define MUI_FINISHPAGE_RUN_TEXT "PDF Stamp を起動する"
!else if "${SCOPE}" == "system"
  RequestExecutionLevel admin
  !define SCOPE_ROOT HKLM
  !define OTHER_ROOT HKCU
  !define DEFAULT_DIR "$PROGRAMFILES64\PDF Stamp"
  !define SHELL_CONTEXT all
!else
  !error "SCOPE must be user or system"
!endif

Var Update
Var AddPath
Var PathOwnership
Var PathCheckbox
Var AllowCollision
Var Result
Var Detail
Var SetupMutex

!define MUI_CUSTOMFUNCTION_ABORT SetupAborted
!define MUI_PAGE_CUSTOMFUNCTION_PRE DirectoryPre
!insertmacro MUI_PAGE_DIRECTORY
Page custom OptionsCreate OptionsLeave
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Japanese"

!macro SetupFunction PREFIX
Function ${PREFIX}AcquireSetupMutex
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Global\MeBio.PDFStamp.Setup") p.r0 ?e'
  Pop $1
  ${If} $0 P= 0
  ${OrIf} $1 == 183
    MessageBox MB_OK|MB_ICONSTOP "セットアップを開始できません。ほかの PDF Stamp インストーラーやアンインストーラーを閉じて再実行してください。" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  ; Keep the handle open until the process exits.
  StrCpy $SetupMutex $0
FunctionEnd

Function ${PREFIX}ReadDetail
  StrCpy $Detail ""
  ClearErrors
  FileOpen $0 "$PLUGINSDIR\detail.txt" r
  ${IfNot} ${Errors}
    FileReadUTF16LE $0 $Detail
    FileClose $0
  ${EndIf}
  DetailPrint "$Detail"
FunctionEnd
!macroend
!insertmacro SetupFunction ""
!insertmacro SetupFunction "un."

!macro RunSetup PREFIX ACTION FLAG OPTION
  Delete "$PLUGINSDIR\detail.txt"
  nsExec::Exec '"$PLUGINSDIR\setup.exe" ${ACTION} ${SCOPE} "$INSTDIR\." ${FLAG} ${OPTION}'
  Pop $Result
  ${If} $Result != 0
  ${AndIf} $Result != 10
  ${AndIf} $Result != 11
    Call ${PREFIX}ReadDetail
  ${EndIf}
!macroend

Function .onInit
  Call AcquireSetupMutex
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "PDF Stamp には Windows 11 x64 が必要です。" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  SetRegView 64
  SetShellVarContext ${SHELL_CONTEXT}
  StrCpy $Update 0
  StrCpy $AddPath 1
  StrCpy $PathOwnership 0
  StrCpy $AllowCollision 0
  ReadRegStr $0 ${SCOPE_ROOT} "${UNINSTALL_KEY}" "InstallLocation"
  ${If} $0 != ""
    ${If} $INSTDIR != ""
    ${AndIf} $INSTDIR != $0
      MessageBox MB_OK|MB_ICONSTOP "更新ではインストール先を変更できません。先にアンインストールしてください。" /SD IDOK
      SetErrorLevel 1
      Abort
    ${EndIf}
    StrCpy $INSTDIR $0
    StrCpy $Update 1
    ReadRegDWORD $PathOwnership ${SCOPE_ROOT} "${UNINSTALL_KEY}" "PathAdded"
    ${If} $PathOwnership != 1
      StrCpy $PathOwnership 0
    ${Else}
      ReadRegDWORD $1 ${SCOPE_ROOT} "${UNINSTALL_KEY}" "PathCreated"
      ${If} $1 == 1
        StrCpy $PathOwnership 2
      ${EndIf}
    ${EndIf}
  ${ElseIf} $INSTDIR == ""
    StrCpy $INSTDIR "${DEFAULT_DIR}"
  ${EndIf}

  ReadRegStr $0 ${OTHER_ROOT} "${UNINSTALL_KEY}" "InstallLocation"
  ${If} $0 != ""
    MessageBox MB_OK|MB_ICONEXCLAMATION "もう一方の範囲にも PDF Stamp がインストールされています。PATH では先に見つかった方が使われます。$\r$\n$0" /SD IDOK
  ${EndIf}
FunctionEnd

Function SetupAborted
  SetErrorLevel 1
FunctionEnd

Function DirectoryPre
  ${If} $Update == 1
    Abort
  ${EndIf}
FunctionEnd

Function OptionsCreate
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${NSD_CreateLabel} 0 0 100% 28u "インストール先$\r$\n$INSTDIR"
  Pop $0
  ${If} $Update == 1
    ${NSD_CreateLabel} 0 30u 100% 24u "更新ではインストール先を変更できません。移動する場合は先にアンインストールしてください。"
    Pop $0
  ${EndIf}
  ${NSD_CreateCheckbox} 0 60u 100% 18u "PATH に追加する（CLI をどこからでも実行できるようにする）"
  Pop $PathCheckbox
  ${NSD_SetState} $PathCheckbox $AddPath
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:インストール"
  nsDialogs::Show
FunctionEnd

Function OptionsLeave
  ${NSD_GetState} $PathCheckbox $AddPath
FunctionEnd

Section "PDF Stamp"
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "generated\setup.exe"
  CreateDirectory "$PLUGINSDIR\payload"
  ClearErrors
  FileOpen $0 "$PLUGINSDIR\payload\uninstall-files.txt" w
  IfErrors stage_failed
  FileWriteUTF16LE /BOM $0 "uninstall.exe$\r$\nuninstall-files.txt$\r$\n"
  !insertmacro WriteManifest $0
  FileClose $0
  IfErrors stage_failed

  !insertmacro RunSetup "" check $Update 0
  ${If} $Result == 2
    MessageBox MB_YESNO|MB_DEFBUTTON2|MB_ICONEXCLAMATION "配置予定のファイルと同じ名前のファイルが見つかりました。該当する既存ファイルを置き換えますか？$\r$\n$Detail" /SD IDNO IDYES replace
    Goto failed
    replace:
    StrCpy $AllowCollision 1
  ${ElseIf} $Result == 3
    MessageBox MB_OK|MB_ICONSTOP "もう一方の範囲と同じフォルダにはインストールできません。別のフォルダを選んでください。$\r$\n$Detail" /SD IDOK
    Goto failed
  ${ElseIf} $Result != 0
    Goto show_error
  ${EndIf}

  ClearErrors
  !insertmacro StageFiles
  IfErrors stage_failed
  WriteUninstaller "$PLUGINSDIR\payload\uninstall.exe"
  IfErrors stage_failed
  !insertmacro RunSetup "" install $Update $AllowCollision
  ${If} $Result != 0
    Goto show_error
  ${EndIf}

  !insertmacro RunSetup "" path $PathOwnership $AddPath
  ${If} $Result == 0
    StrCpy $PathOwnership 0
    StrCpy $1 0
  ${ElseIf} $Result == 10
    StrCpy $PathOwnership 1
    StrCpy $1 0
  ${ElseIf} $Result == 11
    StrCpy $PathOwnership 1
    StrCpy $1 1
  ${Else}
    Goto show_error
  ${EndIf}
  SetOutPath "$INSTDIR"
  ClearErrors
  CreateShortcut "$SMPROGRAMS\PDF Stamp.lnk" "$INSTDIR\PdfStamp.exe"
  WriteRegDWORD ${SCOPE_ROOT} "${UNINSTALL_KEY}" "PathAdded" $PathOwnership
  WriteRegDWORD ${SCOPE_ROOT} "${UNINSTALL_KEY}" "PathCreated" $1
  WriteRegStr ${SCOPE_ROOT} "${UNINSTALL_KEY}" "DisplayName" "PDF Stamp"
  WriteRegStr ${SCOPE_ROOT} "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr ${SCOPE_ROOT} "${UNINSTALL_KEY}" "Publisher" "MeBio Co., Ltd."
  WriteRegStr ${SCOPE_ROOT} "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr ${SCOPE_ROOT} "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr ${SCOPE_ROOT} "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD ${SCOPE_ROOT} "${UNINSTALL_KEY}" "EstimatedSize" ${ESTIMATED_KIB}
  SetOutPath "$TEMP"
  IfErrors show_error done

  stage_failed:
    StrCpy $Detail "$PLUGINSDIR\payload"
  show_error:
    MessageBox MB_OK|MB_ICONSTOP "インストールを完了できませんでした。アプリを終了し、表示された項目を確認して再実行してください。$\r$\n$Detail" /SD IDOK
  failed:
    SetErrorLevel 1
    Abort
  done:
SectionEnd

Function un.onInit
  Call un.AcquireSetupMutex
  SetRegView 64
  SetShellVarContext ${SHELL_CONTEXT}
FunctionEnd

Section "Uninstall"
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "generated\setup.exe"
  ReadRegDWORD $PathOwnership ${SCOPE_ROOT} "${UNINSTALL_KEY}" "PathAdded"
  ${If} $PathOwnership == 1
    ReadRegDWORD $1 ${SCOPE_ROOT} "${UNINSTALL_KEY}" "PathCreated"
    ${If} $1 == 1
      StrCpy $PathOwnership 2
    ${EndIf}
  ${Else}
    StrCpy $PathOwnership 0
  ${EndIf}

  !insertmacro RunSetup "un." uninstall 0 0
  ${If} $Result == 0
    !insertmacro RunSetup "un." path $PathOwnership 0
  ${EndIf}
  ${If} $Result == 0
    !insertmacro RunSetup "un." finish-uninstall 0 0
  ${EndIf}
  ${If} $Result != 0
    MessageBox MB_OK|MB_ICONSTOP "アンインストールを完了できませんでした。アプリを終了し、表示された項目を確認して再実行してください。$\r$\n$Detail" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  Delete "$SMPROGRAMS\PDF Stamp.lnk"
  DeleteRegKey ${SCOPE_ROOT} "${UNINSTALL_KEY}"
  SetOutPath "$TEMP"
SectionEnd
