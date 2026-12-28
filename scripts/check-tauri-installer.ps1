# Installs, updates, upgrades and uninstalls the Tauri build and checks what
# each step leaves behind. It changes the Windows user it runs as (Start menu,
# uninstall entry, login entry, %LOCALAPPDATA%\Token Huddle), so it only runs
# on a throwaway GitHub Actions runner. Build the setup first: npm run tauri:dist
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This replaces an installed Token Huddle. It only runs in GitHub Actions.' }

$root = Split-Path $PSScriptRoot
$version = (Get-Content "$root\package.json" -Raw | ConvertFrom-Json).version
$appId = (Get-Content "$root\src-tauri\app\tauri.conf.json" -Raw | ConvertFrom-Json).identifier
$setup = "$root\dist\tauri\Token-Huddle-Setup-$version.exe"
$dir = "$env:LOCALAPPDATA\Token Huddle"
$exe = "$dir\token-huddle.exe"
$shortcut = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Token Huddle.lnk"
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Token Huddle'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$approvedKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$settingsFile = "$env:APPDATA\Token Huddle\settings.json"
$claude = "$env:RUNNER_TEMP\claude"

function Assert($ok, $what) {
  if (-not $ok) { throw "FAILED: $what" }
  Write-Host "ok - $what"
}

# Waits for child processes too: an uninstaller runs from a copy it starts.
function Invoke-Exe($file, $arguments) {
  $process = Start-Process -FilePath $file -ArgumentList $arguments -Wait -PassThru
  Assert ($process.ExitCode -eq 0) "$(Split-Path $file -Leaf) $arguments exits 0"
}

# The user turned on "Start with Windows" and connected Claude Code. $loginExe:
# the copy of Token Huddle that starts with Windows.
function Set-Connected($loginExe = $exe) {
  foreach ($key in $runKey, $approvedKey) { if (-not (Test-Path $key)) { $null = New-Item $key -Force } }
  Set-ItemProperty $runKey -Name $appId -Value "`"$loginExe`""
  Set-ItemProperty $approvedKey -Name $appId -Value ([byte[]](2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)) -Type Binary
  Set-ItemProperty $runKey -Name 'Another program' -Value 'another.exe'
  $null = New-Item $claude, (Split-Path $settingsFile) -ItemType Directory -Force
  $card = @{ key = 'claude'; provider = 'claude'; options = @{ home = $claude } }
  @{ instances = @($card) } | ConvertTo-Json -Depth 5 | Set-Content $settingsFile -Encoding ascii
  $command = 'powershell -NoProfile -ExecutionPolicy Bypass -File "C:/x/token-huddle-statusline.ps1" "C:/x/claude-claude.json"'
  @{ theme = 'dark'; statusLine = @{ type = 'command'; command = $command } } |
    ConvertTo-Json | Set-Content "$claude\settings.json" -Encoding ascii
}
function Get-LoginCommand { (Get-ItemProperty $runKey).$appId }
function Get-ClaudeSettings { Get-Content "$claude\settings.json" -Raw | ConvertFrom-Json }
function Assert-LoginItemOff {
  Assert ($null -eq (Get-LoginCommand)) 'the login entry is gone'
  Assert ($null -eq (Get-ItemProperty $approvedKey).$appId) "Task Manager's switch for it is gone"
  Assert ((Get-ItemProperty $runKey).'Another program' -eq 'another.exe') "another program's login entry is still there"
}
function Assert-Disconnected {
  $settings = Get-ClaudeSettings
  Assert ($null -eq $settings.statusLine) "the status line is gone from Claude Code's settings"
  Assert ($settings.theme -eq 'dark') "Claude Code's other settings are still there"
}
function Assert-StillConnected {
  Assert ((Get-LoginCommand) -eq "`"$exe`"") 'the login entry still starts the installed app'
  Assert ($null -ne (Get-ClaudeSettings).statusLine) 'Claude Code is still connected'
}

# A stand-in for the installed app that records how it is started.
$env:STARTS_LOG = "$env:RUNNER_TEMP\starts.log"
$recorder = "$env:RUNNER_TEMP\recorder.exe"
Add-Type -OutputType WindowsApplication -OutputAssembly $recorder -TypeDefinition @'
using System;
using System.IO;
static class Recorder {
  static void Main(string[] args) {
    File.AppendAllText(Environment.GetEnvironmentVariable("STARTS_LOG"), string.Join(" ", args) + "\n");
  }
}
'@

# The uninstaller deletes the uninstall key, so a value added to it is gone
# afterwards exactly when the uninstaller ran.
function Set-Traps {
  Copy-Item $recorder $exe -Force
  Remove-Item $env:STARTS_LOG -ErrorAction SilentlyContinue
  Set-ItemProperty $uninstallKey -Name Probe -Value 1
}
function Test-Uninstalled { -not (Get-ItemProperty $uninstallKey -ErrorAction SilentlyContinue).Probe }
function Test-RealApp { (Get-FileHash $exe).Hash -ne (Get-FileHash $recorder).Hash }

Write-Host '--- First install'
Invoke-Exe $setup '/S'
Assert (Test-Path $exe) "the app is in $dir"
Assert ((Get-ItemProperty $uninstallKey).DisplayVersion -eq $version) "Windows lists version $version"
$link = (New-Object -ComObject Shell.Application).NameSpace((Split-Path $shortcut)).ParseName('Token Huddle.lnk')
Assert ($link.ExtendedProperty('System.AppUserModel.ID') -eq $appId) "the Start menu shortcut carries the AppUserModelID $appId"
Assert ($link.GetLink.Path -eq $exe) 'the Start menu shortcut starts the installed app'

function Invoke-Cleanup {
  $process = Start-Process $exe '--uninstall-cleanup' -PassThru
  $null = $process.Handle # Without it, ExitCode stays empty after WaitForExit.
  Assert ($process.WaitForExit(10000)) 'the cleanup ends within 10 s'
  Assert ($process.ExitCode -eq 0) 'the cleanup exits 0'
}

Write-Host '--- The installed app with --uninstall-cleanup, beside an open one'
Set-Connected 'C:\Another copy\Token Huddle.exe'
$app = Start-Process $exe -PassThru
Start-Sleep -Seconds 5
Assert (-not $app.HasExited) 'the app is open'
Invoke-Cleanup
Assert-LoginItemOff
Assert-Disconnected
Assert (-not $app.HasExited) 'the app is still open'
Stop-Process -Id $app.Id -Force
$app.WaitForExit()

Write-Host '--- The same with settings that cannot be read'
Set-Connected
Set-Content $settingsFile '{ not json' -Encoding ascii
Invoke-Cleanup
Assert-LoginItemOff

Write-Host '--- Update mode, as the in-app updater installs'
Set-Connected
Set-Traps
$update = Start-Process $setup '/P /UPDATE /R /ARGS' -PassThru
$null = $update.Handle
# Not Invoke-Exe: its -Wait could also wait for the app that the setup starts.
Assert ($update.WaitForExit(120000)) 'the update ends within 2 minutes'
Assert ($update.ExitCode -eq 0) 'the update exits 0'
Assert (Test-RealApp) 'the update replaced the app'
$deadline = (Get-Date).AddSeconds(30)
do {
  Start-Sleep -Milliseconds 500
  $app = Get-Process token-huddle -ErrorAction SilentlyContinue | Where-Object Path -eq $exe | Select-Object -First 1
} until ($app -or (Get-Date) -gt $deadline)
Assert ($null -ne $app) 'the updated app started again'
$null = $app.Handle
Start-Sleep -Seconds 5
Assert (-not $app.HasExited) 'the updated app stays open'
Stop-Process -Id $app.Id -Force
$app.WaitForExit()
Assert (-not (Test-Uninstalled)) 'the update did not run the uninstaller'
Assert (-not (Test-Path $env:STARTS_LOG)) 'the update did not run the cleanup'
Assert-StillConnected

Write-Host '--- A setup that uninstalls the old version before it installs'
Set-Traps
Invoke-Exe $setup '/P'
Assert (Test-RealApp) 'the setup replaced the app'
Assert (Test-Uninstalled) 'the setup ran the old uninstaller'
Assert (-not (Test-Path $env:STARTS_LOG)) 'the old uninstaller did not run the cleanup'
Assert-StillConnected

Write-Host '--- Uninstall'
Invoke-Exe "$dir\uninstall.exe" '/S'
$deadline = (Get-Date).AddSeconds(60)
while ((Test-Path $uninstallKey) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
Assert (-not (Test-Path $uninstallKey)) 'the uninstall entry is gone'
Assert (-not (Test-Path $shortcut)) 'the Start menu shortcut is gone'
Assert (-not (Test-Path $exe)) 'the app is gone'
Assert-LoginItemOff
Assert-Disconnected
Assert (Test-Path $settingsFile) "Token Huddle's own settings are kept"
