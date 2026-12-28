# What the two installer checks share: check-tauri-installer.ps1 and
# check-handover.ps1. Both change the Windows user they run as, so this stops
# everywhere but on a throwaway GitHub Actions runner.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This replaces an installed Token Huddle. It only runs in GitHub Actions.' }

$root = Split-Path $PSScriptRoot
$version = (Get-Content "$root\package.json" -Raw | ConvertFrom-Json).version
$appId = (Get-Content "$root\src-tauri\app\tauri.conf.json" -Raw | ConvertFrom-Json).identifier
$setup = "$root\dist\tauri\Token-Huddle-Setup-$version.exe"
$dir = "$env:LOCALAPPDATA\Token Huddle"
$exe = "$dir\token-huddle.exe"
$startMenu = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs"
$shortcut = "$startMenu\Token Huddle.lnk"
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Token Huddle'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$approvedKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$settingsFile = "$env:APPDATA\Token Huddle\settings.json"
$claude = "$env:RUNNER_TEMP\claude"

function Assert($ok, $what) {
  if (-not $ok) { throw "FAILED: $what" }
  Write-Host "ok - $what"
}

# Polls $test until it answers something, for at most $seconds.
function Wait-For($seconds, $test) {
  $deadline = (Get-Date).AddSeconds($seconds)
  do {
    $found = & $test
    if ($found) { return $found }
    Start-Sleep -Milliseconds 500
  } until ((Get-Date) -gt $deadline)
}

# Not Start-Process -Wait: that also waits for an app that the setup starts.
function Invoke-Setup($file, $arguments, $from = $env:RUNNER_TEMP, $exitCode = 0) {
  $process = Start-Process $file $arguments -WorkingDirectory $from -PassThru
  $null = $process.Handle # Without it, ExitCode stays empty after WaitForExit.
  Assert ($process.WaitForExit(120000)) "$(Split-Path $file -Leaf) $arguments ends within 2 minutes"
  Assert ($process.ExitCode -eq $exitCode) "$(Split-Path $file -Leaf) $arguments exits $exitCode"
}

function Get-LoginCommand { (Get-ItemProperty $runKey).$appId }
function Get-Shortcut($path) {
  $item = (New-Object -ComObject Shell.Application).NameSpace((Split-Path $path)).ParseName((Split-Path $path -Leaf))
  [pscustomobject]@{
    Target = $item.GetLink.Path
    AppId = $item.ExtendedProperty('System.AppUserModel.ID')
    Activator = $item.ExtendedProperty('System.AppUserModel.ToastActivatorCLSID')
  }
}
function Stop-App($app) {
  Stop-Process -Id $app.Id -Force
  $app.WaitForExit()
}
