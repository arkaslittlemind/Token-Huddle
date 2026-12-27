# Installs, updates, upgrades and uninstalls the Tauri build and checks what
# each step leaves behind. It changes the Windows user it runs as (Start menu,
# uninstall entry, %LOCALAPPDATA%\Token Huddle), so it only runs on a
# throwaway GitHub Actions runner. Build the setup first: npm run tauri:dist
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

function Assert($ok, $what) {
  if (-not $ok) { throw "FAILED: $what" }
  Write-Host "ok - $what"
}

# Waits for child processes too: an uninstaller runs from a copy it starts.
function Invoke-Exe($file, $arguments) {
  $process = Start-Process -FilePath $file -ArgumentList $arguments -Wait -PassThru
  Assert ($process.ExitCode -eq 0) "$(Split-Path $file -Leaf) $arguments exits 0"
}

# A stand-in for the installed app that records how it is started. The real
# app leaves no trace of --uninstall-cleanup until #26.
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

Write-Host '--- The installed app with --uninstall-cleanup'
$process = Start-Process $exe '--uninstall-cleanup' -PassThru
$null = $process.Handle # Without it, ExitCode stays empty after WaitForExit.
Assert ($process.WaitForExit(10000)) 'it ends within 10 s'
Assert ($process.ExitCode -eq 0) 'it exits 0'

Write-Host '--- Update mode, as the in-app updater installs'
Set-Traps
Invoke-Exe $setup '/P /UPDATE'
Assert (Test-RealApp) 'the update replaced the app'
Assert (-not (Test-Uninstalled)) 'the update did not run the uninstaller'
Assert (-not (Test-Path $env:STARTS_LOG)) 'the update did not run the cleanup'

Write-Host '--- A setup that uninstalls the old version before it installs'
Set-Traps
Invoke-Exe $setup '/P'
Assert (Test-RealApp) 'the setup replaced the app'
Assert (Test-Uninstalled) 'the setup ran the old uninstaller'
Assert (-not (Test-Path $env:STARTS_LOG)) 'the old uninstaller did not run the cleanup'

Write-Host '--- Uninstall'
Set-Traps
Invoke-Exe "$dir\uninstall.exe" '/S'
$deadline = (Get-Date).AddSeconds(60)
while ((Test-Path $uninstallKey) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
Assert (-not (Test-Path $uninstallKey)) 'the uninstall entry is gone'
Assert (-not (Test-Path $shortcut)) 'the Start menu shortcut is gone'
Assert (-not (Test-Path $exe)) 'the app is gone'
Assert ((Get-Content $env:STARTS_LOG -Raw).Trim() -eq '--uninstall-cleanup') 'the uninstaller ran the cleanup once'
