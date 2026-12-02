# Проверка живого окна плеера через Win32: прозрачность, сквозные клики,
# горячие клавиши, перетаскивание, размер. Плеер должен быть запущен с --cdp 9333
# (tools\dev-run.ps1). Позади плеера ставится своё окно-мишень, считающее клики.
# Курсор и клавиатура на несколько секунд заняты скриптом.
param([string]$Out = "$env:TEMP\pip-live")
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class U {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint f, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint f);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i);
}
"@
[void][U]::SetProcessDPIAware()

$results = [System.Collections.Generic.List[string]]::new()
function Check($name, $ok, $detail = '') { $results.Add(("{0} {1} {2}" -f ($(if ($ok) { 'OK  ' } else { 'FAIL' }), $name, $detail))) }

# только сборка из проекта: установленную копию пользователя не трогать
$pip = Get-Process pip-player | Where-Object { $_.Path -like "*\target\*" } | Select-Object -First 1
if (-not $pip) { throw "не запущена сборка из target\ (tools\dev-run.ps1)" }
$h = $pip.MainWindowHandle
function Rect { $r = New-Object U+RECT; [void][U]::GetWindowRect($h, [ref]$r); $r }
function ProcAt($x, $y) {
  $p = New-Object U+POINT; $p.X = $x; $p.Y = $y
  $w = [U]::GetAncestor([U]::WindowFromPoint($p), 2); $id = 0
  [void][U]::GetWindowThreadProcessId($w, [ref]$id); $id
}
function Key($vk, [switch]$Ext) {
  $f = if ($Ext) { 1 } else { 0 }
  [U]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero); [U]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero)
  [U]::keybd_event($vk, 0, $f, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40
  [U]::keybd_event($vk, 0, $f -bor 2, [UIntPtr]::Zero)
  [U]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero); [U]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 350
}
function Shot($name) {
  $r = Rect; $w = $r.R - $r.L; $hh = $r.B - $r.T
  $bmp = New-Object System.Drawing.Bitmap $w, $hh
  $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size); $g.Dispose()
  $bmp.Save("$Out\$name.png"); $bmp
}
# Средняя доля «жёлтого» (цвет мишени) в кадре: сквозь прозрачное окно видна мишень
function Yellow($bmp) {
  $n = 0; $y = 0
  for ($x = 4; $x -lt $bmp.Width; $x += 9) { for ($yy = 40; $yy -lt $bmp.Height; $yy += 9) {
    $c = $bmp.GetPixel($x, $yy); $n++; $y += [Math]::Max(0, (($c.R + $c.G) / 2) - $c.B) } }
  [Math]::Round($y / $n, 1)
}
function Probe { (node "$PSScriptRoot\cdp.mjs" 9333 "window.__pip.inv('probe').then(JSON.stringify)") | ConvertFrom-Json | ConvertFrom-Json }
function Js($expr) { node "$PSScriptRoot\cdp.mjs" 9333 $expr }
function MoveAbs($x, $y) { [void][U]::SetCursorPos($x, $y); [U]::mouse_event(0x0001, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 15 }
function Drag($x1, $y1, $x2, $y2, [switch]$Alt) {
  if ($Alt) { [U]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero) }
  MoveAbs $x1 $y1; Start-Sleep -Milliseconds 300
  [U]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 250
  for ($i = 1; $i -le 20; $i++) { MoveAbs ([int]($x1 + ($x2 - $x1) * $i / 20)) ([int]($y1 + ($y2 - $y1) * $i / 20)) }
  Start-Sleep -Milliseconds 150
  [U]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
  if ($Alt) { [U]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero) }
  Start-Sleep -Milliseconds 400
}

$cur = New-Object U+POINT; [void][U]::GetCursorPos([ref]$cur)
$r0 = Rect
# ---- мишень позади плеера ----
$clicks = "$Out\clicks.txt"; Set-Content $clicks ''
$targetScript = @"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();' -Name P -Namespace Q
[Q.P]::SetProcessDPIAware() | Out-Null
`$f = New-Object Windows.Forms.Form
`$f.Text = 'pip-test-target'; `$f.FormBorderStyle = 'None'; `$f.BackColor = [Drawing.Color]::Yellow
`$f.StartPosition = 'Manual'; `$f.ShowInTaskbar = `$false
`$f.Bounds = New-Object Drawing.Rectangle ($($r0.L) - 40), ($($r0.T) - 40), ($($r0.R - $r0.L) + 80), ($($r0.B - $r0.T) + 80)
`$f.Add_MouseDown({ [IO.File]::AppendAllText('$clicks', 'click ') })
Add-Type -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);' -Name S -Namespace T
`$f.Add_Shown({ [T.S]::ShowWindow(`$f.Handle, 1) | Out-Null; [T.S]::ShowWindow(`$f.Handle, 1) | Out-Null; `$f.Activate() })
[Windows.Forms.Application]::Run(`$f)
"@
$tp = Start-Process powershell -ArgumentList '-NoProfile', '-Command', $targetScript -PassThru
Start-Sleep 2.5
$tw = (Get-Process -Id $tp.Id).MainWindowHandle
try {
  $cx = [int](($r0.L + $r0.R) / 2); $cy = [int](($r0.T + $r0.B) / 2)
  Key 0x52  # Ctrl+Alt+R — исходное состояние
  Check 'поверх мишени' ((ProcAt $cx $cy) -eq $pip.Id)
  $ex = [U]::GetWindowLong($h, -20); Check 'поверх всех (WS_EX_TOPMOST)' (($ex -band 8) -ne 0)

  $a = Shot '1-opaque'; $ya = Yellow $a
  for ($i = 0; $i -lt 5; $i++) { Key 0x28 -Ext }  # Ctrl+Alt+↓ ×5
  $p = Probe; Check 'Ctrl+Alt+↓ → прозрачность 50%' ($p.layered -and $p.alpha -eq 128) "alpha=$($p.alpha)"
  Start-Sleep -Milliseconds 400
  $b = Shot '2-half'; $yb = Yellow $b
  Check 'сквозь окно видно мишень' ($yb -gt $ya + 20) "жёлтого $ya → $yb"
  Key 0x26 -Ext; $p = Probe; Check 'Ctrl+Alt+↑ → 60%' ($p.alpha -eq 153) "alpha=$($p.alpha)"

  Key 0x54  # Ctrl+Alt+T
  $p = Probe; Check 'Ctrl+Alt+T → клики сквозь' $p.transparent
  Check 'под курсором мишень, не плеер' ((ProcAt $cx $cy) -eq $tp.Id)
  Set-Content $clicks ''
  MoveAbs $cx $cy; Start-Sleep -Milliseconds 200
  [U]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60; [U]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep 0.8
  Check 'щелчок дошёл до мишени' ((Get-Content $clicks -Raw) -match 'click')
  Key 0x54
  $p = Probe; Check 'Ctrl+Alt+T ещё раз → клики ловятся' (-not $p.transparent)
  Check 'под курсором снова плеер' ((ProcAt $cx $cy) -eq $pip.Id)

  Key 0x54; Key 0x52  # сквозь + прозрачность → «вернуть управление»
  $p = Probe; Check 'Ctrl+Alt+R → всё сброшено' ((-not $p.transparent) -and (-not $p.layered)) "layered=$($p.layered) transparent=$($p.transparent)"

  Key 0x48; Start-Sleep 0.3; Check 'Ctrl+Alt+H прячет' (-not [U]::IsWindowVisible($h))
  Key 0x48; Start-Sleep 0.3; Check 'Ctrl+Alt+H показывает' ([U]::IsWindowVisible($h))

  $before = Js "(()=>{const v=document.querySelector('video');return v?v.paused:null})()"
  Key 0x50; Start-Sleep 0.5
  $after = Js "(()=>{const v=document.querySelector('video');return v?v.paused:null})()"
  Check 'Ctrl+Alt+P пауза/продолжить' ($before -ne $after -and $after -ne 'null') "paused $before → $after"

  # перетаскивание за верхнюю кромку (ниже рамки размера, она ~8 px)
  # (x = значок ⠿ слева на панели; панель выезжает при наведении)
  $r = Rect; MoveAbs ($r.L + 200) ($r.T + 12); Start-Sleep 0.5
  Drag ($r.L + 15) ($r.T + 14) ($r.L - 85) ($r.T - 66)
  $r2 = Rect; $s = "сдвиг $($r.L - $r2.L),$($r.T - $r2.T), размер $($r2.R-$r2.L)x$($r2.B-$r2.T)"
  Check 'тянется за верхнюю кромку' (($r.L - $r2.L) -ge 80 -and ($r.T - $r2.T) -ge 60 -and ($r2.B - $r2.T) -eq ($r.B - $r.T)) $s
  # верхняя рамка (первые пиксели) меняет высоту
  $r = Rect; Drag ($r.L + 200) ($r.T + 2) ($r.L + 200) ($r.T - 40)
  $r2 = Rect; Check 'верхняя рамка меняет высоту' ((($r2.B - $r2.T) - ($r.B - $r.T)) -ge 30) "выше на $(($r2.B - $r2.T) - ($r.B - $r.T))"
  # Alt + мышь посреди видео
  $r = Rect; $mx = [int](($r.L + $r.R) / 2); $my = [int](($r.T + $r.B) / 2)
  Drag $mx $my ($mx + 60) ($my + 50) -Alt
  $r3 = Rect; Check 'Alt + мышь тащит за середину' (($r3.L - $r.L) -ge 40 -and ($r3.T - $r.T) -ge 30) "сдвиг $($r3.L - $r.L),$($r3.T - $r.T)"
  # к левому краю экрана: Windows Snap не должен развернуть окно на полэкрана
  $r = Rect; Drag ($r.L + 15) ($r.T + 14) 0 ($r.T + 14); Start-Sleep -Milliseconds 500
  $r5 = Rect; $s = "слева $($r5.L), размер $($r5.R-$r5.L)x$($r5.B-$r5.T)"
  Check 'у края экрана не прилипает' ($r5.L -lt 0 -and ($r5.R - $r5.L) -eq ($r.R - $r.L) -and ($r5.B - $r5.T) -eq ($r.B - $r.T)) $s
  [void][U]::SetWindowPos($h, [IntPtr]::Zero, $r.L, $r.T, 0, 0, 0x15)
  # размер за правый нижний угол
  # рамка размера слева, справа и снизу — невидимые 8 px снаружи картинки
  $r = Rect; Drag ($r.R - 4) ($r.B - 4) ($r.R - 124) ($r.B - 74)
  $r4 = Rect; $dw = ($r.R - $r.L) - ($r4.R - $r4.L); $dh = ($r.B - $r.T) - ($r4.B - $r4.T)
  Check 'размер меняется за угол' ($dw -ge 80 -and $dh -ge 40) "меньше на $dw x $dh"
  $t = Js "(()=>{const t=document.querySelector('[data-pip-target]');if(!t)return null;const r=t.getBoundingClientRect();return [Math.round(r.width),Math.round(r.height),innerWidth,innerHeight].join(',')})()"
  Check 'плеер подстроился под новый размер' ($t -match '^"(\d+),(\d+),\1,\2"$') $t
  Shot '3-final' | Out-Null
  # вернуть окно на место
  [void][U]::SetWindowPos($h, [IntPtr]::Zero, $r0.L, $r0.T, $r0.R - $r0.L, $r0.B - $r0.T, 0x14)
} finally {
  Stop-Process -Id $tp.Id -ErrorAction SilentlyContinue
  [void][U]::SetCursorPos($cur.X, $cur.Y)
}
$results
