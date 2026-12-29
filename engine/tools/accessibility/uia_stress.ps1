# Cây đổi 60 lần mỗi giây trong lúc hai tiến trình khác hỏi không ngừng. Mã 0 là đạt.
#   pwsh engine/tools/accessibility/uia_stress.ps1 -Exe <accessibility_window.exe> [-Seconds 25] [-Closes 5]
param([Parameter(Mandatory)][string]$Exe, [int]$Seconds = 25, [int]$Closes = 5)
. "$PSScriptRoot/win.ps1"
$shell = (Get-Process -Id $PID).Path
$script:Clients = @()
$problems = [Collections.Generic.List[string]]::new()

function Start-Query($App, [switch]$NoWait) {
    $script:Started++
    $log = Join-Path $Out "query$($script:Started).out"
    $p = Start-Process $shell -ArgumentList '-NoProfile', '-File', "$PSScriptRoot/uia_query.ps1", '-Window', "$($App.Window)" -PassThru -NoNewWindow -RedirectStandardOutput $log -RedirectStandardError "$log.err"
    $null = $p.Handle
    $client = [pscustomobject]@{ Process = $p; Log = $log }
    $script:Clients += $client
    if (-not $NoWait) { Wait-Query $client }
    $client
}
function Wait-Query($Client) {
    [void](Wait-Until { $Client.Process.HasExited -or ((Get-Content $Client.Log -Encoding utf8 -ErrorAction SilentlyContinue) -match 'lượt=') } 20000)
    if (-not ((Get-Content $Client.Log -Encoding utf8 -ErrorAction SilentlyContinue) -match 'lượt=')) { throw "tiến trình hỏi không chạy: $(Get-Content "$($Client.Log).err" -Raw)" }
}
function Last-Line($Client) { Get-Content $Client.Log -Encoding utf8 -ErrorAction SilentlyContinue | Select-Object -Last 1 }
function Code($Value) { if ($Value -is [int]) { '{0} (0x{0:X8})' -f $Value } else { "$Value" } }

$owner = [Win]::GetForegroundWindow()
$apps = @()
try {
    $app = Start-App $Exe '--stress'; $apps += $app
    function Focus-Count([string]$To) { ([regex]::Matches((Read-Log $app), "có focus: $To")).Count }
    $h = $app.Window
    $a = Start-Query $app -NoWait; $b = Start-Query $app -NoWait; Wait-Query $a; Wait-Query $b
    $count = [ordered]@{ 'focus tới' = 0; 'focus đi' = 0; 'đổi cỡ' = 0; 'thu nhỏ' = 0; 'menu mở' = 0; 'bấm khi menu mở' = 0; 'vào/ra kéo (giả lập)' = 0; 'tắt tiến trình hỏi' = 0 }
    $slow = 0.0
    $root = $AE::FromHandle($h)
    $button = Wait-Until { Find-Name $root 'Bấm thử' }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $round = 0
    while ($sw.Elapsed.TotalSeconds -lt $Seconds -and -not $app.Process.HasExited) {
        $round++
        if ($sw.Elapsed.TotalSeconds -lt 0.7 * $Seconds) {
            # Windows không cho tiến trình nền gọi SetForegroundWindow, nhưng cửa sổ mới mở thì được ra trước: mở rồi đóng một cửa
            # sổ phụ là một lượt mất và được focus thật.
            $lost = Focus-Count 'false'; $got = Focus-Count 'true'
            $other = Start-App $Exe; $apps += $other
            if (Wait-Until { (Focus-Count 'false') -gt $lost } 1000) { $count['focus đi']++ }
            $code = Close-App $other
            if ($code -ne 0) { $problems.Add("cửa sổ phụ: mã $(Code $code)") }
            if (Wait-Until { (Focus-Count 'true') -gt $got } 1000) { $count['focus tới']++ }
        }
        else {
            # Sau pha focus: mở lại từ thu nhỏ không đưa cửa sổ ra trước.
            [void][Win]::ShowWindow($h, 6); if (Wait-Until { [Win]::IsIconic($h) } 1000) { $count['thu nhỏ']++ }
            Start-Sleep -Milliseconds 100; [void][Win]::ShowWindow($h, 9)
        }
        foreach ($s in @(@(900, 700), @(420, 300), @(640, 520))) { [void][Win]::SetWindowPos($h, [IntPtr]::Zero, 0, 0, $s[0], $s[1], 0x0016); $count['đổi cỡ']++; Start-Sleep -Milliseconds 30 }

        # Menu hệ thống bằng lệnh Alt+Space của Windows; đóng bằng WM_CANCELMODE.
        [void][Win]::PostMessage($h, 0x0112, [IntPtr]0xF100, [IntPtr]0x20)
        if (Wait-Until { [Win]::InMenu($h) } 1000) {
            $count['menu mở']++
            $before = ([regex]::Matches((Read-Log $app), 'nhãn: ')).Count
            try { $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() } catch { $problems.Add("bấm khi menu mở: $_") }
            if ((Wait-Until { ([regex]::Matches((Read-Log $app), 'nhãn: ')).Count -gt $before } 1500) -and [Win]::InMenu($h)) { $count['bấm khi menu mở']++ }
            [void][Win]::PostMessage($h, 0x001F, [IntPtr]::Zero, [IntPtr]::Zero)
            if (-not (Wait-Until { -not [Win]::InMenu($h) } 1500)) { $problems.Add('menu không đóng') }
        }
        # Kéo thật cần chuột; ở đây chỉ gửi hai thông điệp mà AccessKit xử lý, với đổi cỡ ở giữa.
        [void][Win]::PostMessage($h, 0x0231, [IntPtr]::Zero, [IntPtr]::Zero)
        [void][Win]::SetWindowPos($h, [IntPtr]::Zero, 0, 0, 700, 480, 0x0016)
        [void][Win]::PostMessage($h, 0x0232, [IntPtr]::Zero, [IntPtr]::Zero); $count['vào/ra kéo (giả lập)']++

        if ($round % 4 -eq 0) { Wait-Query $b; "   (tắt đột ngột) $(Last-Line $b)"; Stop-Process -Id $b.Process.Id -Force; $count['tắt tiến trình hỏi']++; $b = Start-Query $app -NoWait }
        $ping = [Win]::Ping($h, 3000)
        if ($ping -lt 0) { $problems.Add("vòng $($round): cửa sổ không trả lời trong 3 giây") } else { $slow = [Math]::Max($slow, $ping) }
    }
    "== $round vòng trong $([int]$sw.Elapsed.TotalSeconds) giây; trả lời chậm nhất $([Math]::Round($slow, 1)) ms"
    $count.GetEnumerator() | ForEach-Object { "   $($_.Key): $($_.Value)"; if ($_.Value -eq 0) { $problems.Add("$($_.Key): không lần nào") } }
    "   tiến trình hỏi: $(Last-Line $a)"
    if ($app.Process.HasExited) { $problems.Add("chương trình tự thoát: $(Code $app.Process.ExitCode)") }
    else {
        [void][Win]::SetForegroundWindow($h)
        $code = Close-App $app
        "== đóng giữa lúc đang hỏi: mã $(Code $code)"
        if ($code -ne 0) { $problems.Add("đóng lần chính: mã $(Code $code)") }
    }
    if ((Read-Log $app) -match 'panicked') { $problems.Add('có panic ở lượt chính') }
    '-- nhật ký (dòng nhịp, panic)'; (Read-Log $app) -split "`n" | Where-Object { $_ -match 'nhịp|panic|run trả về' } | Select-Object -Last 8

    # Mở, hỏi, rồi đóng ngay. Lượt lẻ tắt tiến trình hỏi ngay trước khi đóng (F11).
    for ($i = 1; $i -le $Closes; $i++) {
        $short = Start-App $Exe '--stress'; $apps += $short
        $q = Start-Query $short
        [void][Win]::SetForegroundWindow($short.Window)
        if ($i % 2) { Stop-Process -Id $q.Process.Id -Force }
        $code = Close-App $short
        "== mở/đóng $($i): mã $(Code $code), tiến trình hỏi bị tắt trước: $([bool]($i % 2))"
        if ($code -ne 0 -or (Read-Log $short) -match 'panicked') { $problems.Add("mở/đóng $($i): mã $(Code $code)"); Read-Log $short }
        if (-not $q.Process.HasExited) { Stop-Process -Id $q.Process.Id -Force }
    }
} finally {
    $script:Clients | ForEach-Object { if (-not $_.Process.HasExited) { Stop-Process -Id $_.Process.Id -Force } }
    $apps | ForEach-Object { Stop-App $_.Process }
    [void][Win]::SetForegroundWindow($owner)
}
$problems | ForEach-Object { "HỎNG $_" }
"KẾT QUẢ: $($problems.Count) chỗ hỏng"
exit [int]($problems.Count -gt 0)
