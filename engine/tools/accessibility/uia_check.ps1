# Tìm cửa sổ, in cây UIA, bấm nút, đọc lại nhãn, đọc chữ trong ô nhập. Mã 0 là đạt.
#   pwsh engine/tools/accessibility/uia_check.ps1 -Exe <accessibility_window.exe>
param([Parameter(Mandatory)][string]$Exe)
. "$PSScriptRoot/win.ps1"
$script:Failed = 0
function Check([string]$What, $Got, $Want) {
    $ok = "$Got" -ceq "$Want"
    if (-not $ok) { $script:Failed++ }
    '{0} {1}: "{2}"{3}' -f $(if ($ok) { 'ĐẠT ' } else { 'HỎNG' }), $What, $Got, $(if ($ok) { '' } else { " (cần ""$Want"")" })
}
$Invoke = [Windows.Automation.InvokePattern]::Pattern
$Value = [Windows.Automation.ValuePattern]::Pattern
$Text = [Windows.Automation.TextPattern]::Pattern

$owner = [Win]::GetForegroundWindow()
$app = Start-App $Exe
try {
    "== $([Environment]::OSVersion.VersionString); dpi=$([Win]::GetDpiForWindow($app.Window))"
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $root = $AE::FromHandle($app.Window)
    $button = Wait-Until { Find-Name $root 'Bấm thử' }
    if (-not $button) { Show-Tree $root; throw 'cây thật không tới trong 5 giây' }
    "cây thật tới sau $($sw.ElapsedMilliseconds) ms kể từ lần hỏi đầu"
    Show-Tree $root

    Check 'tên cửa sổ' $root.Current.Name 'Pavo accessibility_window'
    $label = Find-Name $root 'Xin chào'
    Check 'nhãn: loại' $label.Current.ControlType.ProgrammaticName 'ControlType.Text'
    Check 'nút: loại' $button.Current.ControlType.ProgrammaticName 'ControlType.Button'
    $edit = Find-Name $root 'Họ tên'
    Check 'ô nhập: loại' $edit.Current.ControlType.ProgrammaticName 'ControlType.Edit'
    Check 'ô nhập: giá trị' $edit.GetCurrentPattern($Value).Current.Value 'Nguyễn Văn A'
    $doc = $edit.GetCurrentPattern($Text).DocumentRange
    Check 'ô nhập: TextPattern' $doc.GetText(-1) 'Nguyễn Văn A'
    $range = $doc.Clone(); $range.ExpandToEnclosingUnit('Word')
    Check 'ô nhập: từ đầu' $range.GetText(-1).Trim() 'Nguyễn'
    $range = $doc.Clone(); $range.ExpandToEnclosingUnit('Character'); [void]$range.Move('Character', 4)
    Check 'ô nhập: ký tự thứ năm' $range.GetText(-1) 'ễ'
    $scale = [Win]::GetDpiForWindow($app.Window) / 96
    Check 'nút: rộng (px)' ([Math]::Round($button.Current.BoundingRectangle.Width)) ([Math]::Round(140 * $scale))

    # Dòng cuối trống: xin dời quá xa phải dừng ở cuối chữ, không lặp đủ số bước (mỗi giây khoảng mười triệu).
    $notes = Find-Name $root 'Ghi chú'
    Check 'ghi chú: giá trị' $notes.GetCurrentPattern($Value).Current.Value "ab cd`n"
    $all = $notes.GetCurrentPattern($Text).DocumentRange
    foreach ($unit in 'Character', 'Word') {
        $range = $all.Clone(); $range.MoveEndpointByRange('End', $all, 'Start')
        $moved = $range.MoveEndpointByUnit('End', $unit, 1000000)
        Check "ghi chú: dời điểm cuối theo $unit thì dừng" ($moved -lt 10) 'True'
        Check "ghi chú: tới cuối chữ theo $unit" $range.CompareEndpoints('End', $all, 'End') 0
    }

    $button.GetCurrentPattern($Invoke).Invoke()
    [void](Wait-Until { $label.Current.Name -ne 'Xin chào' } 3000)
    Check 'nhãn sau khi bấm (F12, F13)' $label.Current.Name 'Đã bấm 1 lần'
    $edit.SetFocus()
    Check 'focus vào ô nhập bằng UIA (F13)' ([bool](Wait-Until { $edit.Current.HasKeyboardFocus } 3000)) 'True'
    $edit.GetCurrentPattern($Value).SetValue('Trần Bình')
    [void](Wait-Until { $edit.GetCurrentPattern($Value).Current.Value -eq 'Trần Bình' } 3000)
    Check 'đặt giá trị bằng UIA' $edit.GetCurrentPattern($Value).Current.Value 'Trần Bình'

    Check 'mã thoát' (Close-App $app) 0
    Check 'stderr có panic' ((Read-Log $app) -match 'panicked') 'False'
    '-- nhật ký chương trình'; Read-Log $app
} finally {
    Stop-App $app.Process
    [void][Win]::SetForegroundWindow($owner)
}
"KẾT QUẢ: $($script:Failed) chỗ hỏng"
exit [int]($script:Failed -gt 0)
