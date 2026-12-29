# In cây UI Automation của một cửa sổ Pavo đang chạy: đúng những gì Windows đưa cho trình đọc màn hình.
#   pwsh -File engine/tools/accessibility/uia_tree.ps1 -Id <mã tiến trình>
param([Parameter(Mandatory)][int]$Id)
. "$PSScriptRoot/win.ps1"
$window = [Win]::Find($Id)
if ($window -eq [IntPtr]::Zero) { throw "tiến trình $Id không có cửa sổ Pavo nào đang hiện" }
$walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker

# Các trạng thái mà node khai, mỗi loại lấy từ mẫu điều khiển của nó.
function Get-State($node) {
  $read = @(
    @([System.Windows.Automation.ValuePattern]::Pattern, { param($c) "value=`"$($c.Value)`"" }),
    @([System.Windows.Automation.RangeValuePattern]::Pattern, { param($c) "range=$($c.Value) ($($c.Minimum)..$($c.Maximum))" }),
    @([System.Windows.Automation.TogglePattern]::Pattern, { param($c) "toggle=$($c.ToggleState)" }),
    @([System.Windows.Automation.SelectionItemPattern]::Pattern, { param($c) "selected=$($c.IsSelected)" }),
    @([System.Windows.Automation.ExpandCollapsePattern]::Pattern, { param($c) "expand=$($c.ExpandCollapseState)" })
  )
  foreach ($pair in $read) {
    $pattern = $null
    if ($node.TryGetCurrentPattern($pair[0], [ref]$pattern)) { & $pair[1] $pattern.Current }
  }
}

function Write-Node($node, [int]$depth) {
  $now = $node.Current
  $role = $now.ControlType.ProgrammaticName -replace '^ControlType\.', ''
  $focus = if ($now.HasKeyboardFocus) { '*' } else { '' }
  $off = if ($now.IsEnabled) { '' } else { ' disabled' }
  "$('  ' * $depth)$focus$role `"$($now.Name)`"$off $(@(Get-State $node) -join ' ')".TrimEnd()
  for ($child = $walker.GetFirstChild($node); $child; $child = $walker.GetNextSibling($child)) { Write-Node $child ($depth + 1) }
}

Write-Node ([System.Windows.Automation.AutomationElement]::FromHandle($window)) 0
