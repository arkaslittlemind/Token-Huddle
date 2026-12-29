# Runs an installer check in a process of its own. If that crashes or hangs, the
# step still ends, and its log says why: Windows names the module that crashed.
param([Parameter(Mandatory)][string] $Script, [string] $Arguments = '', [int] $Seconds = 960)

$start = Get-Date
# Shares this console, so the log is live.
$check = Start-Process powershell "-NoProfile -ExecutionPolicy Bypass -File `"$Script`" $Arguments" -NoNewWindow -PassThru
$null = $check.Handle # Without it, ExitCode stays empty after WaitForExit.
if (-not $check.WaitForExit($Seconds * 1000)) {
  Write-Host "::error::$Script did not end within $Seconds s"
  Stop-Process -Id $check.Id -Force
  exit 1
}
if ($check.ExitCode -notin 0, 1) {
  Write-Host ("::error::$Script crashed with exit code 0x{0:X8}" -f $check.ExitCode)
  Start-Sleep -Seconds 5 # Windows writes the report after the process has ended.
  Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Id = 1000, 1001, 1026; StartTime = $start } -ErrorAction SilentlyContinue |
    ForEach-Object { Write-Host "$($_.TimeCreated) $($_.ProviderName) $($_.Id)`n$($_.Message)" }
  exit 1
}
exit $check.ExitCode
