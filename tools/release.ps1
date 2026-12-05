# Выпуск PiP Player.
#   powershell -File tools\release.ps1          — собрать с подписью и выложить на GitHub
#   powershell -File tools\release.ps1 -Build   — только собрать: установщик и latest.json в dist\
#
# Версия — из src-tauri\tauri.conf.json, в Cargo.toml должна быть та же.
# Что нового — раздел «## <версия>» в CHANGES.md (уходит и на страницу выпуска,
# и в latest.json).
#
# Ключ подписи лежит ВНЕ репозитория: %USERPROFILE%\.tauri\pip-player.key.
# Открытая половина вшита в программу: без этого ключа ни один следующий
# выпуск не поставится обновлением — только руками.
param([switch]$Build)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Set-Location $root

$repo = 'BurnSIx-hub/pip-player'
$key = Join-Path $env:USERPROFILE '.tauri\pip-player.key'

$ver = (Get-Content src-tauri\tauri.conf.json -Raw -Encoding UTF8 | ConvertFrom-Json).version
$cargoVer = ((Select-String -Path src-tauri\Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value)
if ($ver -ne $cargoVer) { throw "версии расходятся: tauri.conf.json $ver, Cargo.toml $cargoVer" }
if (-not (Test-Path $key)) { throw "нет ключа подписи: $key" }

$changes = Get-Content CHANGES.md -Encoding UTF8
$notes = @(); $on = $false
foreach ($l in $changes) {
  if ($l -eq "## $ver") { $on = $true; continue }
  if ($l -match '^## ') { $on = $false }
  if ($on) { $notes += $l }
}
$notes = ($notes -join "`n").Trim()
if (-not $notes) { throw "в CHANGES.md нет раздела «## $ver»" }

if (-not $Build -and (git status --porcelain)) { throw 'есть незакоммиченные правки — сначала коммит' }

# Путь к ключу, а не содержимое; пароль у ключа пустой (CI=true — не спрашивать)
$env:TAURI_SIGNING_PRIVATE_KEY = $key
$env:CI = 'true'
cmd /c "npx --yes @tauri-apps/cli@2 build --bundles nsis 2>&1" | Select-String -Pattern 'error|Finished|warning'
if ($LASTEXITCODE -ne 0) { throw 'сборка упала' }

$bundle = "src-tauri\target\release\bundle\nsis\PiP Player_${ver}_x64-setup.exe"
if (-not (Test-Path "$bundle.sig")) { throw "подпись не появилась: $bundle.sig" }
New-Item -ItemType Directory -Force dist | Out-Null
$exe = "PiP-Player-$ver-setup.exe"
Copy-Item $bundle "dist\$exe" -Force

$latest = [ordered]@{
  version   = $ver
  notes     = $notes
  pub_date  = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
  platforms = [ordered]@{
    'windows-x86_64' = [ordered]@{
      signature = (Get-Content "$bundle.sig" -Raw).Trim()
      url       = "https://github.com/$repo/releases/download/v$ver/$exe"
    }
  }
}
[IO.File]::WriteAllText((Join-Path $root 'dist\latest.json'), ($latest | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding $false))
"собрано: dist\$exe и dist\latest.json"
if ($Build) { return }

$nf = Join-Path $env:TEMP "pip-notes-$ver.md"
[IO.File]::WriteAllText($nf, $notes, (New-Object Text.UTF8Encoding $false))
# Метка ставится на main GitHub'а — сначала отправить туда коммит выпуска
# (0.1.4 вышла с меткой на коммите 0.1.3, метку пришлось переносить)
git push origin main
if ($LASTEXITCODE -ne 0) { throw 'git push не прошёл' }
gh release create "v$ver" "dist\$exe" dist\latest.json --repo $repo --target (git rev-parse HEAD) --title "PiP Player $ver" --notes-file $nf
if ($LASTEXITCODE -ne 0) { throw 'gh release create не прошёл' }
"выложено: https://github.com/$repo/releases/tag/v$ver"
