# SPDX-License-Identifier: Apache-2.0
#
# Installs, uses, updates and removes Audio Ninja on this computer. For a test computer
# only: it deletes this person's Audio Ninja setup.
#
# Usage: packaging/windows/test.ps1 OLD-setup.exe NEW-setup.exe
param([Parameter(Mandatory)] [string] $Old, [Parameter(Mandatory)] [string] $New)
$ErrorActionPreference = 'Stop'

$app = "$env:LOCALAPPDATA\Programs\Audio Ninja"
$setup = "$env:APPDATA\audio-ninja"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\io.github.mr-u0b0dy.audioninja_is1'

function Step($what) { Write-Host "`n== $what" }
function Fail($what) {
  Write-Host "FAILED: $what"
  Get-Content "$env:LOCALAPPDATA\audio-ninja\daemon.log", "$env:TEMP\speaker.log", "$env:TEMP\setup.log" -Tail 40 -ErrorAction SilentlyContinue | Out-Host
  Get-Process audio-ninja* | Format-Table Id, Path | Out-Host
  exit 1
}
function WaitFor($what, [scriptblock] $test) {
  foreach ($i in 1..60) {
    try { if (& $test) { return } } catch { }
    Start-Sleep -Milliseconds 500
  }
  Fail $what
}
function Api($path) { (Invoke-WebRequest "http://127.0.0.1:8080$path" -TimeoutSec 5 -UseBasicParsing).Content }
function Answers { try { [bool](Api '/api/v1/status') } catch { $false } }
function Daemon { Get-Process audio-ninja-daemon -ErrorAction SilentlyContinue }
function UserPath { (Get-Item HKCU:\Environment).GetValue('Path', '', 'DoNotExpandEnvironmentNames') }
function Install($file) {
  $p = Start-Process $file '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=$env:TEMP\setup.log" -PassThru
  if (-not $p.WaitForExit(180000)) { Fail "$file takes too long" }
  if ($p.ExitCode -ne 0) { Fail "$file ended with $($p.ExitCode)" }
}
# As Windows does at sign-in.
function SignIn {
  Get-Process audio-ninja-* | Stop-Process -Force
  Start-Sleep 1
  $command = Get-ItemPropertyValue $run 'Audio Ninja'
  if ($command -notmatch '^"([^"]+)" (.*)$') { Fail "can't read $command" }
  Start-Process $Matches[1] $Matches[2]
  WaitFor "the daemon doesn't start at sign-in" { Answers }
}

Step 'Install the old version'
Remove-Item $setup, "$env:LOCALAPPDATA\audio-ninja" -Recurse -Force -ErrorAction SilentlyContinue
$mine = '%USERPROFILE%\bin;C:\Tools (x86)'
New-ItemProperty HKCU:\Environment Path -Value $mine -PropertyType ExpandString -Force | Out-Null
Install $Old
WaitFor "the daemon doesn't answer after installing" { Answers }
if ((Api '/') -notmatch '<title>Audio Ninja') { Fail 'the daemon has no app in it' }
if ((Daemon).Path -ne "$app\audio-ninja-daemon.exe") { Fail 'another daemon runs' }
if ((Daemon).MainWindowHandle -ne 0) { Fail 'the daemon has a window' }
if (-not (Get-Item "$app\THIRD-PARTY-LICENSES.txt").Length) { Fail 'no licences' }
if (-not (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Audio Ninja.lnk")) { Fail 'not in the Start menu' }
$oldVersion = Get-ItemPropertyValue $uninstall DisplayVersion

Step 'The programs, in a new terminal'
if ((UserPath) -ne "$mine;$app") { Fail "the Path is $(UserPath)" }
foreach ($program in 'audio-ninja', 'audio-ninja-daemon', 'audio-ninja-speaker') {
  & "$app\$program.exe" --help | Out-Null
  if ($LASTEXITCODE -ne 0) { Fail "$program doesn't start" }
  # Not every Windows has Microsoft's C runtime.
  $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$app\$program.exe"))
  if ($text -match '(?i)(vcruntime|msvcp)\d+\w*\.dll') { Fail "$program needs $($Matches[0])" }
}
$text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$app\audio-ninja-gui.exe"))
if ($text -match '(?i)(vcruntime|msvcp)\d+\w*\.dll') { Fail "the window needs $($Matches[0])" }
& "$app\audio-ninja.exe" layout set stereo
if ($LASTEXITCODE -ne 0) { Fail 'the command line' }

Step 'At the next sign-in, with options, and the speaker program connects'
Set-Content "$setup\daemon.env" "DAEMON_OPTIONS='--speaker-port 4850 --timesync-port 4851 --updates-url http://127.0.0.1:9999/test-releases.json'"
SignIn
# With the address: the firewall keeps it from looking for the daemon until somebody allows it.
Start-Process "$app\audio-ninja-speaker.exe" '--server 127.0.0.1 --id test --name "In the kitchen" --output null' -WindowStyle Hidden `
  -RedirectStandardOutput "$env:TEMP\speaker.log"
WaitFor "the speaker isn't in the daemon's list" { (Api '/api/v1/sinks') -match 'In the kitchen' }

Step 'What the app says about the next update'
$server = Start-Process python '-m', 'http.server', '9999', '--bind', '127.0.0.1', '-d', "`"$PSScriptRoot\..`"" -WindowStyle Hidden -PassThru
WaitFor 'the made-up releases' { Invoke-WebRequest http://127.0.0.1:9999/test-releases.json -UseBasicParsing }
& "$app\audio-ninja.exe" updates check
if ((Api '/api/v1/updates') -notmatch 'Download audio-ninja-windows-x86_64-setup.exe ') { Fail "wrong steps: $(Api '/api/v1/updates')" }
Stop-Process $server.Id

Step 'The window opens and reaches the daemon'
Start-Process "$app\audio-ninja-gui.exe"
WaitFor "the window doesn't open" { (Get-Process audio-ninja-gui).MainWindowTitle -eq 'Audio Ninja' }
WaitFor 'the window has no connection to the daemon' {
  $webview = (Get-Process msedgewebview2).Id
  Get-NetTCPConnection -RemotePort 8080 -State Established | Where-Object OwningProcess -In $webview
}

Step 'Update to the new version, while everything runs'
$before = Get-FileHash "$setup\daemon.toml"
$id = (Daemon).Id
Install $New
$newVersion = Get-ItemPropertyValue $uninstall DisplayVersion
if ($oldVersion -eq $newVersion) { Fail "both versions are $newVersion" }
Write-Host "$oldVersion -> $newVersion"
WaitFor "the daemon doesn't answer after the update" { (Answers) -and (Daemon).Id -ne $id }
if ((Get-FileHash "$setup\daemon.toml").Hash -ne $before.Hash) { Fail 'the update changed the setup' }
if ((UserPath) -ne "$mine;$app") { Fail "the Path is $(UserPath)" }

Step 'Who stopped it before an update keeps it stopped'
Daemon | Stop-Process -Force
Install $Old
Install $New
Start-Sleep 3
if (Daemon) { Fail 'an update started a daemon that was stopped' }
SignIn

Step 'Remove'
$p = Start-Process "$app\unins000.exe" '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -PassThru
$p.WaitForExit(120000) | Out-Null
# It goes on from a copy of itself, to delete the file it was started from.
WaitFor "$app is still there" { -not (Test-Path $app) }
WaitFor 'something still runs' { -not (Get-Process audio-ninja*) }
if ((UserPath) -ne $mine) { Fail "the Path is $(UserPath)" }
if ((Get-Item $run).GetValue('Audio Ninja')) { Fail 'it still starts at sign-in' }
if (Test-Path $uninstall) { Fail 'Windows still lists it' }
if (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Audio Ninja.lnk") { Fail 'still in the Start menu' }
if ((Get-FileHash "$setup\daemon.toml").Hash -ne $before.Hash) { Fail 'removing touched the setup' }

Step "All passed on $((Get-CimInstance Win32_OperatingSystem).Caption)"
