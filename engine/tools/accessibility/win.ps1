# Phần dùng chung của các script trợ năng. Chỉ gửi thông điệp tới cửa sổ của tiến trình do script mở, không gửi phím hay chuột.
#requires -Version 7
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class Win {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] struct GUITHREADINFO { public int Size; public uint Flags; public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret; public RECT CaretRect; }
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref GUITHREADINFO info);
  [DllImport("user32.dll")] static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, IntPtr l, uint flags, uint ms, out IntPtr result);
  [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr context);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsHungAppWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  public static void DpiAware() { SetProcessDpiAwarenessContext(new IntPtr(-4)); }
  public static IntPtr Find(int pid) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid && IsWindowVisible(h)) { var s = new StringBuilder(128); GetClassName(h, s, 128);
        if (s.ToString() == "Window Class") { found = h; return false; } }
      return true; }, IntPtr.Zero);
    return found;
  }
  public static bool InMenu(IntPtr h) {
    uint pid; var info = new GUITHREADINFO(); info.Size = Marshal.SizeOf(info);
    return GetGUIThreadInfo(GetWindowThreadProcessId(h, out pid), ref info) && (info.Flags & 4) != 0;
  }
  // Mili giây luồng cửa sổ cần để trả lời WM_NULL; -1 là không trả lời trong `ms`.
  public static double Ping(IntPtr h, uint ms) {
    var sw = System.Diagnostics.Stopwatch.StartNew(); IntPtr r;
    return SendMessageTimeout(h, 0, IntPtr.Zero, IntPtr.Zero, 0, ms, out r) == IntPtr.Zero ? -1 : sw.Elapsed.TotalMilliseconds;
  }
}
'@
[Win]::DpiAware()
$AE = [Windows.Automation.AutomationElement]
$Raw = [Windows.Automation.TreeWalker]::RawViewWalker
$Out = Join-Path ([IO.Path]::GetTempPath()) "pavo-accessibility-$PID"
New-Item -ItemType Directory -Force $Out | Out-Null
$script:Started = 0

function Wait-Until([scriptblock]$Test, [int]$Ms = 5000) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $Ms) {
        try { $__hit = & $Test } catch [Windows.Automation.ElementNotAvailableException] { $__hit = $null }
        if ($__hit) { return $__hit }
        Start-Sleep -Milliseconds 20
    }
    $null
}

function Start-App([string]$Exe, [string[]]$Flags = @(), [switch]$NoWindowOk) {
    $script:Started++
    $log = Join-Path $Out "app$($script:Started)"
    $a = @{ FilePath = $Exe; PassThru = $true; NoNewWindow = $true; RedirectStandardOutput = "$log.out"; RedirectStandardError = "$log.err" }
    if ($Flags) { $a.ArgumentList = $Flags }
    $p = Start-Process @a
    $null = $p.Handle
    $h = Wait-Until { $p.HasExited -or [Win]::Find($p.Id) -ne [IntPtr]::Zero } 20000
    $h = [Win]::Find($p.Id)
    if ($h -eq [IntPtr]::Zero -and -not $NoWindowOk) { Stop-App $p | Out-Null; throw "không thấy cửa sổ của $Exe" }
    [pscustomobject]@{ Process = $p; Id = $p.Id; Window = $h; Log = $log }
}

# Chỉ dùng khi tiến trình không tự thoát; đúng PID đã mở.
function Stop-App($Process) {
    if (-not $Process.HasExited) { Stop-Process -Id $Process.Id -Force; [void]$Process.WaitForExit(3000) }
}

function Close-App($App, [int]$Ms = 8000) {
    [void][Win]::PostMessage($App.Window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $App.Process.WaitForExit($Ms)) { Stop-App $App.Process; return 'TREO' }
    $App.Process.ExitCode
}

function Read-Log($App) { (Get-Content "$($App.Log).out", "$($App.Log).err" -Encoding utf8 -ErrorAction SilentlyContinue) -join "`n" }

function Find-Name($Root, [string]$Name) {
    $Root.FindFirst('Descendants', [Windows.Automation.PropertyCondition]::new($AE::NameProperty, $Name))
}

function Get-Patterns($Element) { ($Element.GetSupportedPatterns() | ForEach-Object { $_.ProgrammaticName -replace 'PatternIdentifiers\.Pattern$' }) -join ',' }

function Show-Tree($Element, [int]$Depth = 0) {
    $i = $Element.Current
    $r = $i.BoundingRectangle
    $focus = if ($i.HasKeyboardFocus) { ' <focus>' } else { '' }
    $box = if ($r.IsEmpty) { '-' } else { "$($r.X),$($r.Y) $($r.Width)x$($r.Height)" }
    '{0}{1} "{2}" [{3}] khung={4} focus_được={5}{6}' -f ('  ' * $Depth), ($i.ControlType.ProgrammaticName -replace '^ControlType\.'), $i.Name, (Get-Patterns $Element), $box, $i.IsKeyboardFocusable, $focus
    $child = $Raw.GetFirstChild($Element)
    while ($child) { Show-Tree $child ($Depth + 1); $child = $Raw.GetNextSibling($child) }
}
