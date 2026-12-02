# Пересобрать отладочную сборку и запустить с отладкой WebView2 на порту 9333 и без звука.
#   powershell -File tools\dev-run.ps1 [адрес]
param([string]$Url = '')
$ErrorActionPreference = 'Stop'
Get-Process pip-player -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500
Push-Location "$PSScriptRoot\..\src-tauri"
try {
  cmd /c "cargo build 2>&1" | Select-String -Pattern '^(error|warning)' -Context 0, 8
  if ($LASTEXITCODE -ne 0) { throw 'сборка упала' }
  $a = @('--mute', '--cdp', '9333')
  if ($Url) { $a += @('--url', $Url) }
  Start-Process -FilePath (Resolve-Path .\target\debug\pip-player.exe) -ArgumentList $a
} finally { Pop-Location }
