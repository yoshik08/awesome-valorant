# Installs SexyVal 3.0.1 (old\), gives it data, puts new\ over it and checks what is left. Only for a throwaway PC:
# .github/workflows/upgrade-test.yml runs it on GitHub's.
param([ValidateSet('updater', 'byhand')] $Way)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'This removes SexyVal and its data. Not on a real PC.' }
$old = Join-Path $env:LOCALAPPDATA 'Programs\SexyVal'; $data = Join-Path $env:APPDATA 'SexyVal'; $mine = Join-Path $env:APPDATA 'SexyVal 4'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'; $guid = '77099947-dcbe-5780-abd4-b1163651ee3a'
New-Item -ItemType Directory -Force logs | Out-Null
$bad = 0
function Check($what, $ok) { if ($ok) { "ok    $what" } else { $script:bad++; "WRONG $what" } }
function Wait-For($what, $seconds, $test) { $t = [Diagnostics.Stopwatch]::StartNew(); while (-not (& $test)) { if ($t.Elapsed.TotalSeconds -gt $seconds) { "waited $seconds s for: $what"; return }; Start-Sleep 1 }; "$what after $([int]$t.Elapsed.TotalSeconds) s" }

Get-Process SexyVal -ErrorAction SilentlyContinue | Stop-Process -Force
if (Test-Path "$old\Uninstall.exe") { Start-Process "$old\Uninstall.exe" '/S' -Wait; Start-Sleep 5 }
Remove-Item $data, $mine, (Join-Path $env:LOCALAPPDATA 'SexyVal 4') -Recurse -Force -ErrorAction SilentlyContinue
Start-Process old\SexyVal-Setup-3.0.1.exe '/S' -Wait
Check '3.0.1 is installed' ((Test-Path "$old\SexyVal.exe") -and (Test-Path "$old\resources\app.asar"))

New-Item -ItemType Directory -Force "$data\matches" | Out-Null
'{"settingsVersion":2,"closeToTray":true,"launchAtStartup":true,"valWebSync":false,"stretchEnabled":true,"liveDensity":"detailed","autoUpdate":true}' | Set-Content "$data\settings.json" -Encoding utf8NoBOM
'{"v":1,"entries":[{"id":"a","vp":1000,"at":1}]}' | Set-Content "$data\spending.json" -Encoding utf8NoBOM
'3.0.1' | Set-Content "$data\last-version.txt" -NoNewline
'{}' | Set-Content "$data\matches\00000000-0000-0000-0000-000000000001.v2.json"
$before = (Get-FileHash "$data\spending.json").Hash

$setup = (Get-ChildItem new\SexyVal-Setup-*.exe).FullName
if ($Way -eq 'updater') {
  $feed = Start-Process python '-m http.server 8123 --bind 127.0.0.1 --directory new' -PassThru -RedirectStandardError logs\feed.txt
  $env:SEXYVAL_UPDATE_FEED_URL = 'http://127.0.0.1:8123'
  Start-Process "$old\SexyVal.exe" '--hidden'
  # It looks after 30 seconds and installs at a quiet moment.
  Wait-For 'the old one is gone' 420 { -not (Test-Path "$old\resources\app.asar") }
  Copy-Item "$data\logs\*", "$data\*.log" logs -ErrorAction SilentlyContinue
} else {
  # Not -Wait: that would wait for the app it starts, too.
  $i = Start-Process $setup '/S --force-run' -PassThru; if (-not $i.WaitForExit(180000)) { throw 'the installer hangs' }
}
Wait-For 'the new one runs' 90 { Get-Process SexyVal -ErrorAction SilentlyContinue | ? { $_.Path -eq "$old\SexyVal.exe" } }
Wait-For 'the data came along' 60 { Test-Path "$mine\moved-in.json" }
Start-Sleep 8
Get-Content logs\feed.txt -ErrorAction SilentlyContinue

$exe = Get-Item "$old\SexyVal.exe" -ErrorAction SilentlyContinue
Check "4.0.0 is in the old one's place" ($exe -and $exe.VersionInfo.ProductVersion -eq '4.0.0' -and $exe.VersionInfo.ProductName -eq 'SexyVal')
Check 'nothing of Electron is left' (-not (Test-Path "$old\resources") -and -not (Test-Path "$old\Uninstall SexyVal.exe"))
Check 'Windows lists one SexyVal, 4.0.0' ((@(Get-ChildItem HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall | % { Get-ItemProperty $_.PSPath } | ? { $_.DisplayName -match '^SexyVal' }) | % DisplayVersion) -join ',' -eq '4.0.0')
Check 'Start menu and desktop shortcuts' ((Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\SexyVal.lnk") -and (Test-Path (Join-Path ([Environment]::GetFolderPath('Desktop')) 'SexyVal.lnk')))
Check 'the old data is untouched' ((Test-Path "$data\settings.json") -and (Get-FileHash "$data\spending.json").Hash -eq $before)
$s = if (Test-Path "$mine\settings.json") { Get-Content "$mine\settings.json" -Raw | ConvertFrom-Json }
Check 'settings came along' ($s.liveDensity -eq 'detailed' -and $s.closeToTray -and $s.launchAtStartup)
Check 'Stretch waits to be switched on' ($s.stretchEnabled -eq $false)
Check 'purchases and matches came along' ((Test-Path "$mine\spending.json") -and (Test-Path "$mine\matches\00000000-0000-0000-0000-000000000001.v2.json"))
$p = Get-Process SexyVal -ErrorAction SilentlyContinue
Check 'one SexyVal runs' (@($p).Count -eq 1)
$starts = (Get-ItemProperty $run).'com.sexyval.app'
"starts with Windows: $starts"
Check 'it still starts with Windows, once' ($starts -like "*\Programs\SexyVal\SexyVal.exe*--hidden")
$p | Stop-Process -Force; if ($feed) { $feed | Stop-Process -Force }
"$bad wrong"; exit $bad
