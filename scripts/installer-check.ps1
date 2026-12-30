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

# In CI, scripts/fetch-packages.sh gets the packages while a check already runs.
function Wait-ForPackages {
  Write-Host '--- Waiting for the packages'
  while (-not (Test-Path "$root\dist\ready")) {
    if (Test-Path "$root\dist\failed") { throw 'FAILED: the packages did not arrive, see the step before' }
    Start-Sleep -Seconds 1
  }
}

function Assert($ok, $what) {
  if (-not $ok) { throw "FAILED: $what" }
  Write-Host "ok - $what"
}

# Polls $test until it answers something, for at most $seconds. Windows denies
# access to a file or folder that it is deleting, so that means "not yet".
function Wait-For($seconds, $test) {
  $deadline = (Get-Date).AddSeconds($seconds)
  do {
    $found = $null
    try { $found = & $test } catch [UnauthorizedAccessException] { Write-Host "not yet: $_" }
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
# Windows' shell objects run in a process of their own: a check once died of an
# access violation in its own process, and they are the only suspect. A process
# that dies is shown in the log and started again; what it reads is still checked.
function Invoke-Shortcut($arguments) {
  $answer = "$env:RUNNER_TEMP\shortcut.json"
  foreach ($try in 1..3) {
    $process = Start-Process powershell "-NoProfile -ExecutionPolicy Bypass -File `"$PSScriptRoot\shortcut.ps1`" $arguments" -RedirectStandardOutput $answer -NoNewWindow -PassThru
    $null = $process.Handle # Without it, ExitCode stays empty after WaitForExit.
    if (-not $process.WaitForExit(20000)) {
      Stop-App $process
      $ended = 'did not end within 20 s'
    } elseif ($process.ExitCode -eq 0) {
      return Get-Content $answer -Raw | ConvertFrom-Json
    } else {
      $ended = 'ended with exit code 0x{0:X8}' -f $process.ExitCode
    }
    Write-Host "::warning::shortcut.ps1 $ended (try $try of 3): $arguments"
  }
  throw 'FAILED: shortcut.ps1 did not work three times'
}
function Get-Shortcut($path) { Invoke-Shortcut "`"$path`"" }
function Set-Shortcut($path, $target) { $null = Invoke-Shortcut "`"$path`" `"$target`"" }
function Stop-App($app) {
  Stop-Process -Id $app.Id -Force
  $app.WaitForExit()
}
