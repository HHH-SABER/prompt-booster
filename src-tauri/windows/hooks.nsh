# hooks.nsh — Prompt Booster NSIS 安装向导钩子
; 注意：本文件必须保存为 UTF-8 with BOM（0xEF 0xBB 0xBF），
; 否则 makensis 解析中文字符串时会乱码。
;
; Tauri 2.13.0 模板在顶部即 !include 本文件，此时 ${PRODUCTNAME}、
; ${If}、${NSD_*}、MUI_BGCOLOR 等宏/变量尚未定义，
; 因此所有相关代码必须写在宏体内，不要写在顶层。

!macro NSIS_HOOK_PREFINISHPAGE
  ; 完成页回调：SHOW 在页面显示时创建复选框，LEAVE 在离开页面时落盘
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW FinishPageShowAutoStart
  !define MUI_PAGE_CUSTOMFUNCTION_LEAVE FinishPageLeaveAutoStart
  !undef MUI_FINISHPAGE_RUN_FUNCTION
  !define MUI_FINISHPAGE_RUN_FUNCTION ApplyAutoStartAndRunMainBinary

  Var AutoStartCheckbox
  Var AutoStartApplied

  ; 完成页显示：在“Show Readme / 运行程序”正下方对齐创建“开机自启”复选框
  Function FinishPageShowAutoStart
    Push $0
    Push $1
    Push $2
    Push $3
    Push $4
    Push $5
    Push $6
    Push $7

    StrCpy $AutoStartApplied "0"

    ; 按安装器语言选择文案（2052 = 简体中文）
    ${If} $LANGUAGE == 2052
      StrCpy $0 "开机自动启动 ${PRODUCTNAME}"
    ${Else}
      StrCpy $0 "Start ${PRODUCTNAME} automatically at Windows login"
    ${EndIf}

    ${NSD_CreateCheckbox} 120u 135u 185u 10u $0
    Pop $AutoStartCheckbox

    ; 背景色与完成页一致，默认不勾选
    SetCtlColors $AutoStartCheckbox "" "${MUI_BGCOLOR}"
    ${NSD_Uncheck} $AutoStartCheckbox

    ; 用 ShowReadme 与 Run 控件的坐标差计算步距，
    ; 将复选框精确对齐到 ShowReadme 正下方（兼容任意 DPI）
    System::Call '*(i, i, i, i)p.r1'

    ; ShowReadme 相对 $mui.FinishPage 的坐标：left=$2 top=$3 right=$4 bottom=$5
    System::Call 'user32::GetWindowRect(p $mui.FinishPage.ShowReadme, p $1)'
    System::Call 'user32::MapWindowPoints(p 0, p $mui.FinishPage, p $1, i 2)'
    System::Call '*$1(i .r2, i .r3, i .r4, i .r5)'

    ; Run 控件相对 $mui.FinishPage 的 top → $6
    System::Call 'user32::GetWindowRect(p $mui.FinishPage.Run, p $1)'
    System::Call 'user32::MapWindowPoints(p 0, p $mui.FinishPage, p $1, i 2)'
    System::Call '*$1(i, i .r6, i, i)'

    ; 步距 = ShowReadme.top - Run.top；异常时兜底为 ShowReadme 自身高度 + 8px
    IntOp $7 $3 - $6
    ${If} $7 <= 0
      IntOp $7 $5 - $3
      IntOp $7 $7 + 8
    ${EndIf}

    ; 新坐标：Y = ShowReadme 下方一行；宽高取 ShowReadme 的宽高
    IntOp $6 $3 + $7
    IntOp $4 $4 - $2
    IntOp $5 $5 - $3

    System::Free $1

    ${If} $4 > 0
    ${AndIf} $5 > 0
      System::Call 'user32::SetWindowPos(p $AutoStartCheckbox, p 0, i $2, i $6, i $4, i $5, i 0x0014)'
    ${EndIf}

    Pop $7
    Pop $6
    Pop $5
    Pop $4
    Pop $3
    Pop $2
    Pop $1
    Pop $0
  FunctionEnd

  ; 读取复选框状态并写入开机自启注册表项（幂等，只应用一次）
  Function ApplyAutoStartSelection
    ${If} $AutoStartApplied == "1"
      Return
    ${EndIf}
    StrCpy $AutoStartApplied "1"
    Push $0
    ${NSD_GetState} $AutoStartCheckbox $0
    ${If} $0 == ${BST_CHECKED}
      WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\""
    ${EndIf}
    Pop $0
  FunctionEnd

  ; 勾选“运行程序”时的运行函数：先应用自启设置，再以普通用户权限启动主程序
  Function ApplyAutoStartAndRunMainBinary
    Call ApplyAutoStartSelection
    nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" ""
  FunctionEnd

  ; 离开完成页（无论是否勾选“运行程序”）也应用自启设置
  Function FinishPageLeaveAutoStart
    Call ApplyAutoStartSelection
  FunctionEnd
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; 仅在非更新卸载时删除开机自启项（更新模式保留用户设置）
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
  ${EndIf}
!macroend
