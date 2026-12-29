# Moves a real 0.1.4 (Electron) install to the Tauri build, started as 0.1.4's
# own updater starts it, and checks what the user has afterwards. Runs only in
# GitHub Actions. Build the setup first: npm run dist
#
# Each part is one runner's work in verify.yml, and starts from the same user of
# 0.1.4. The sections of a part build on each other; the parts do not.
param([Parameter(Mandatory)][ValidateSet('handover', 'updater', 'failures', 'shortcuts')][string] $Part)
. "$PSScriptRoot\installer-check.ps1"
$null = Start-Transcript "$env:RUNNER_TEMP\handover.log"

$oldDir = "$env:LOCALAPPDATA\Programs\token-huddle"
$oldExe = "$oldDir\Token Huddle.exe"
$oldUninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\03d69dd4-444d-501f-93fc-56f85b5301e8'
$oldInstallKey = 'HKCU:\Software\03d69dd4-444d-501f-93fc-56f85b5301e8'
$clsidKey = 'HKCU:\Software\Classes\CLSID'
$desktopLink = "$([Environment]::GetFolderPath('Desktop'))\Token Huddle.lnk"
$bridge = "$env:APPDATA\Token Huddle\bridge"
$otherApp = "$env:RUNNER_TEMP\other\Token Huddle.exe"

# electron-updater (NsisUpdater.js) starts the setup with these arguments, from
# this folder, in the working folder of the app.
$updaterArguments = '--updated /S --force-run'
$cache = "$env:LOCALAPPDATA\token-huddle-updater"
$downloaded = "$cache\pending\$(Split-Path $setup -Leaf)"
# The Tauri app removes the cache, so each handover needs it again.
function Save-Download {
  $null = New-Item (Split-Path $downloaded) -ItemType Directory -Force
  Copy-Item $setup $downloaded
}

$oldSetup = "$env:RUNNER_TEMP\electron\Token-Huddle-Setup-0.1.4.exe"
$null = New-Item (Split-Path $oldSetup) -ItemType Directory -Force
& curl.exe -sSfL --retry 3 -o $oldSetup 'https://github.com/arkaslittlemind/token-huddle/releases/download/v0.1.4/Token-Huddle-Setup-0.1.4.exe'
Assert ((Get-FileHash $oldSetup).Hash -eq '116995754c4bfc993c7657a62e1021ea48a44cc84ce72ff016602f58bc04dd2b') 'the 0.1.4 setup is the published one'

function Get-ProcessIn($folder) { Get-Process | Where-Object { $_.Path -like "$folder\*" } }
function Get-Activators($program) {
  Get-ChildItem $clsidKey -ErrorAction SilentlyContinue | Where-Object {
    $server = Get-Item "$($_.PSPath)\LocalServer32" -ErrorAction SilentlyContinue
    $server -and $server.GetValue('') -eq $program
  }
}
function Add-Activator($program) {
  $key = "$clsidKey\{$([guid]::NewGuid())}\LocalServer32"
  $null = New-Item $key -Force
  Set-Item $key $program
}
function Set-Login($command) { Set-ItemProperty $runKey -Name $appId -Value $command }

# What Claude Code does: runs the command in its settings with the session on stdin.
function Send-StatusLine($percent, $resetsAt) {
  $command = (Get-Content "$claude\settings.json" -Raw | ConvertFrom-Json).statusLine.command
  $session = "$env:RUNNER_TEMP\session.json"
  @{ rate_limits = @{ five_hour = @{ used_percentage = $percent; resets_at = $resetsAt } } } |
    ConvertTo-Json -Depth 4 | Set-Content $session -Encoding ascii
  $process = Start-Process powershell ($command -replace '^powershell ') -RedirectStandardInput $session -NoNewWindow -Wait -PassThru
  Assert ($process.ExitCode -eq 0) 'the status line command in the Claude Code settings runs'
  $limits = (Get-Content "$bridge\claude-claude.json" -Raw | ConvertFrom-Json).rate_limits
  Assert ($limits.five_hour.resets_at -eq $resetsAt) "it saves the usage of $percent % for the card"
}
# An app that shows the card alerts at 90 % and keeps the reset time of that alert.
function Wait-ForCard($resetsAt) {
  Wait-For 90 {
    $sent = (Get-Content $settingsFile -Raw | ConvertFrom-Json).alertsSent.'claude/five_hour'
    $sent -and $sent.resetsAt -eq $resetsAt * 1000
  }
}

# Every file that must stay as it is, with its hash.
function Get-UserFiles {
  $files = @(Get-Item $settingsFile) + @(Get-ChildItem $bridge, $claude -File)
  ($files | Sort-Object FullName | ForEach-Object { "$($_.FullName) $((Get-FileHash $_.FullName).Hash)" }) -join "`n"
}

function Install-Electron {
  Invoke-Setup $oldSetup '/S'
  Assert ((Get-ItemProperty $oldUninstallKey).DisplayVersion -eq '0.1.4') 'Windows lists 0.1.4'
  Assert (Test-Path $desktopLink) '0.1.4 has a desktop shortcut'
}
function Start-Electron {
  Start-Process $oldExe -WorkingDirectory $oldDir
  Assert (Wait-For 30 { @(Get-ProcessIn $oldDir).Count -ge 3 }) '0.1.4 is open'
}
function Stop-Electron {
  Get-ProcessIn $oldDir | ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
  Assert (Wait-For 30 { -not (Get-ProcessIn $oldDir) }) '0.1.4 is closed again'
}
function Start-Tauri($file = $exe, $arguments = '--') {
  $app = Start-Process $file $arguments -WorkingDirectory $env:RUNNER_TEMP -PassThru
  $null = $app.Handle
  $app
}
# The app looks at the cache right after its start.
function Assert-CacheStays($what, $file = $exe, $arguments = '--') {
  $app = Start-Tauri $file $arguments
  Start-Sleep -Seconds 8
  Assert (-not $app.HasExited) "the app is open: $what"
  Assert ((Test-Path "$cache\installer.exe") -and (Test-Path $downloaded)) 'the cache of the old updater is complete'
  Stop-App $app
}
function Assert-HandedOver {
  Assert (Test-Path $exe) "the Tauri app is in $dir"
  Assert (-not (Test-Path $oldDir)) 'the folder of 0.1.4 is gone'
  Assert (-not (Test-Path $oldInstallKey)) 'the registry key of 0.1.4 is gone'
  $listed = @(Get-ChildItem (Split-Path $uninstallKey) | Where-Object { $_.GetValue('DisplayName') -like 'Token Huddle*' })
  Assert ($listed.Count -eq 1 -and $listed[0].PSChildName -eq 'Token Huddle') 'Windows lists one Token Huddle, the Tauri one'
  Assert-Shortcuts
}
function Assert-Shortcuts {
  $links = @(Get-ChildItem $startMenu -Recurse -Filter '*Huddle*.lnk')
  Assert ($links.Count -eq 1 -and $links[0].FullName -eq $shortcut) 'there is one Start menu entry'
  $link = Get-Shortcut $shortcut
  Assert ($link.Target -eq $exe) 'it starts the Tauri app'
  Assert ($link.AppId -eq $appId) "it carries the AppUserModelID $appId"
  Assert (-not $link.Activator) 'it names no program to start for a click on an alert'
  Assert (-not (Get-Activators $oldExe)) 'Windows has no registration left that starts 0.1.4 for one'
  Assert (@(Get-Activators $otherApp).Count -eq 1) 'the registration of another program is still there'
}

foreach ($key in $runKey, $approvedKey) { if (-not (Test-Path $key)) { $null = New-Item $key -Force } }

if ($Part -eq 'handover') {
  Wait-ForPackages
  Write-Host '--- No Electron install: the login entry of a portable copy stays as it is'
  Set-Login '"C:\Portable\Token-Huddle-0.1.4-portable.exe"'
  Set-ItemProperty $runKey -Name 'Another program' -Value 'another.exe'
  Invoke-Setup $setup '/S'
  Assert ((Get-LoginCommand) -eq '"C:\Portable\Token-Huddle-0.1.4-portable.exe"') 'the login entry is unchanged'
  Assert (-not (Get-ProcessIn $dir)) 'the setup does not start the app by itself'
  Remove-ItemProperty $runKey -Name $appId
  Invoke-Setup "$dir\uninstall.exe" '/S'
  Assert (Wait-For 60 { -not (Test-Path $uninstallKey) }) 'the Tauri build is uninstalled again'
  Remove-Item $desktopLink -ErrorAction SilentlyContinue
}

Write-Host '--- A user of 0.1.4: settings, a Claude Code connection, "Start with Windows" and an alert'
Install-Electron
$null = New-Item $claude, (Split-Path $settingsFile) -ItemType Directory -Force
Remove-Item "$claude\*", $bridge -Recurse -Force -ErrorAction SilentlyContinue
Set-Content "$claude\settings.json" '{ "theme": "dark" }' -Encoding ascii
$settings = Get-Content "$root\test\fixtures\settings-0.1.4.json" -Raw | ConvertFrom-Json
$settings.instances = @(@{ key = 'claude'; provider = 'claude'; label = $null; enabled = $true; alerts = $true; options = @{ home = $claude } })
$settings | ConvertTo-Json -Depth 8 | Set-Content $settingsFile -Encoding ascii
# The Connect of 0.1.4, from the installed app itself, which can run a script as Node does.
$connect = "$env:RUNNER_TEMP\connect.js"
Set-Content $connect -Encoding ascii @'
const [code, home, dataDir] = process.argv.slice(2);
const { connection } = require(code + '/src/main/providers/claude');
connection.connect({ options: { home }, key: 'claude', dataDir, platform: 'win32' });
'@
$env:ELECTRON_RUN_AS_NODE = '1'
$process = Start-Process $oldExe "`"$connect`" `"$oldDir\resources\app.asar`" `"$claude`" `"$bridge`"" -NoNewWindow -Wait -PassThru
Remove-Item Env:ELECTRON_RUN_AS_NODE
Assert ($process.ExitCode -eq 0) 'Claude Code is connected'
Set-Login "`"$oldExe`""
Set-ItemProperty $approvedKey -Name $appId -Value ([byte[]](2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)) -Type Binary

# Another program with the same file name, which must stay open.
$null = New-Item (Split-Path $otherApp) -ItemType Directory -Force
Add-Type -OutputType WindowsApplication -OutputAssembly $otherApp -TypeDefinition @'
using System.IO;
static class Sleeper {
  static void Main(string[] files) {
    foreach (var file in files) {
      new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
    }
    System.Threading.Thread.Sleep(-1);
  }
}
'@
$other = Start-Process $otherApp -PassThru
Add-Activator $otherApp

$reset = [DateTimeOffset]::UtcNow.AddHours(1).ToUnixTimeSeconds()
Send-StatusLine 91 $reset
Start-Electron
Assert (Wait-ForCard $reset) '0.1.4 showed an alert for the card'
Assert (Wait-For 30 { (Get-Shortcut $shortcut).Activator -and (Get-Activators $oldExe) }) '0.1.4 registered itself as the program to start for a click on it'
Wait-ForPackages

if ($Part -eq 'handover') {
  Write-Host '--- The handover, without the restart, so that no app writes to the files'
  # As after a Start menu shortcut that was deleted and made again.
  Add-Activator $oldExe
  $reader = Start-Process $otherApp "`"$oldExe`"" -PassThru
  $before = Get-UserFiles
  Write-Host $before
  Save-Download
  Invoke-Setup $downloaded '--updated /S' $oldDir
  Assert (-not (Get-ProcessIn $oldDir)) '0.1.4 is closed'
  Assert (-not $other.HasExited) 'the other Token Huddle.exe is still open'
  Assert (-not $reader.HasExited) 'a program that only reads the file of 0.1.4 is still open'
  Stop-App $reader
  Assert-HandedOver
  Assert ((Get-UserFiles) -eq $before) 'settings, bridge files and Claude Code settings are byte for byte the same'
  Assert ((Get-LoginCommand) -ceq "`"$exe`"") 'the login entry starts the Tauri app'
  Assert ((Get-Item $runKey).GetValueKind($appId) -eq 'String') 'it is a REG_SZ value, as before'
  Assert ((Get-ItemProperty $approvedKey).$appId[0] -eq 2) "Task Manager's switch for it is unchanged"
  Assert ((Get-ItemProperty $runKey).'Another program' -eq 'another.exe') "another program's login entry is unchanged"
  Assert ((Get-Shortcut $desktopLink).Target -eq $exe) 'the desktop shortcut starts the Tauri app'
  Send-StatusLine 20 $reset

  Write-Host '--- Other runs of the Tauri build leave a cache alone'
  Save-Download
  Copy-Item $downloaded "$cache\installer.exe"
  Assert-CacheStays 'the demo' $exe '--demo'
  Assert-CacheStays 'the portable build' "$root\dist\tauri\Token-Huddle-$version-portable.exe"
  Remove-Item $cache -Recurse

  Write-Host '--- Back on 0.1.4'
  Invoke-Setup "$dir\uninstall.exe" '/S /UPDATE'
  Assert (Wait-For 60 { -not (Test-Path $uninstallKey) }) 'the Tauri build is uninstalled'
  Install-Electron
}

if ($Part -eq 'updater') {
  Write-Host '--- 0.1.4 without a login entry and without the desktop shortcut'
  Stop-Electron
  Send-StatusLine 20 $reset
  Remove-ItemProperty $runKey -Name $appId
  Remove-Item $desktopLink
  Assert (Test-Path "$cache\installer.exe") 'the setup of 0.1.4 left a copy of itself in the cache of the updater'
  Save-Download
  Start-Electron

  Write-Host '--- The handover as the updater of 0.1.4 does it'
  # Keeps the setup file in use, as a setup that still runs when the app starts.
  $running = [IO.File]::Open($downloaded, 'Open', 'Read', 'Read')
  Invoke-Setup $downloaded $updaterArguments $oldDir
  Assert-HandedOver
  Assert ($null -eq (Get-LoginCommand)) 'there is still no login entry'
  Assert (-not (Test-Path $desktopLink)) 'the desktop shortcut that the user removed does not come back'
  $app = Wait-For 30 { Get-ProcessIn $dir | Select-Object -First 1 }
  Assert ($null -ne $app) 'the Tauri app started again'
  Assert (Wait-For 30 { -not (Test-Path "$cache\installer.exe") }) 'the app removed the old setup from the cache of the updater'
  # Its first refresh is at the start, and a later one shows that the open app reads the change.
  Start-Sleep -Seconds 5
  $reset += 6 * 3600
  Send-StatusLine 92 $reset
  Assert (Wait-ForCard $reset) 'the status line updates the card of the Tauri app'
  Assert (Test-Path $downloaded) 'the setup file in use is still there'
  Assert (-not $app.HasExited) 'the Tauri app stays open'
  Stop-App $app
  $running.Close()
  $app = Start-Tauri
  Assert (Wait-For 30 { -not (Test-Path $cache) }) 'the next start removed the rest of the cache'
  Assert (-not $app.HasExited) 'the Tauri app stays open'
  Stop-App $app
}

if ($Part -eq 'failures') {
  Write-Host '--- Handovers that fail'
  Stop-Electron
  $oldFiles = @(Get-ChildItem $oldDir -Recurse -File).Count

  # The old uninstaller would take the new app with it. 2: a setup that stopped itself.
  Invoke-Setup $setup "/S /D=$oldDir\Token Huddle" -exitCode 2
  Assert (-not (Test-Path $uninstallKey)) 'a setup into the folder of 0.1.4 installs nothing'
  Assert (@(Get-ChildItem $oldDir -Recurse -File).Count -eq $oldFiles) 'and leaves 0.1.4 as it is'

  # 0.1.4 has closed itself by now, as after "Install update".
  Save-Download
  Assert (-not (Get-ProcessIn $oldDir)) '0.1.4 is closed'
  $null = New-Item $dir -ItemType Directory -Force
  $null = icacls $dir /deny "${env:USERNAME}:(OI)(CI)(W)"
  Invoke-Setup $downloaded $updaterArguments $oldDir -exitCode 2
  $null = icacls $dir /remove:d $env:USERNAME
  Assert (-not (Get-ProcessIn $dir)) 'a setup that cannot write the new app starts nothing'
  Assert (Test-Path $oldUninstallKey) 'Windows still lists 0.1.4'
  Assert (@(Get-ChildItem $oldDir -Recurse -File).Count -eq $oldFiles) 'its files are all still there'
  Assert ((Get-LoginCommand) -ceq "`"$oldExe`"") 'the login entry still starts it'
  Assert ((Get-Shortcut $shortcut).Target -eq $oldExe) 'the Start menu entry still starts it'
  Assert (Wait-For 30 { @(Get-ProcessIn $oldDir).Count -ge 3 }) '0.1.4 is open again'
  Stop-Electron

  # The old uninstaller fails when a file of 0.1.4 is in use.
  $lock = [IO.File]::Open("$oldDir\resources\app.asar", 'Open', 'Read', 'None')
  Invoke-Setup $downloaded $updaterArguments $oldDir
  $app = Wait-For 30 { Get-ProcessIn $dir | Select-Object -First 1 }
  Assert ($null -ne $app) 'the Tauri app is installed and open'
  Assert ((Get-LoginCommand) -ceq "`"$exe`"") 'the login entry starts the Tauri app'
  Assert-Shortcuts
  Assert (Test-Path $oldUninstallKey) 'Windows still lists 0.1.4'
  Assert (@(Get-ChildItem $oldDir -Recurse -File).Count -eq $oldFiles) 'its files are all still there'
  Stop-App $app
  Assert-CacheStays 'beside 0.1.4'

  Write-Host '--- An update of the Tauri build tries again, and says nothing when that fails too'
  $before = Get-UserFiles
  Invoke-Setup $setup '/P /UPDATE'
  Assert (Test-Path $oldUninstallKey) 'Windows still lists 0.1.4'
  Assert (@(Get-ChildItem $oldDir -Recurse -File).Count -eq $oldFiles) 'its files are all still there'
  Assert-Shortcuts

  Write-Host '--- The next update finishes the handover'
  $lock.Close()
  # As when the user set up 0.1.4 again in between.
  Set-Shortcut $shortcut $oldExe
  Set-Shortcut $desktopLink $oldExe
  Set-Login "`"$oldExe`""
  Invoke-Setup $setup '/P /UPDATE'
  Assert-HandedOver
  Assert ((Get-LoginCommand) -ceq "`"$exe`"") 'the login entry starts the Tauri app'
  Assert ((Get-Shortcut $desktopLink).Target -eq $exe) 'the desktop shortcut starts the Tauri app'
  Assert ((Get-UserFiles) -eq $before) 'settings, bridge files and Claude Code settings are byte for byte the same'
  $reset += 6 * 3600
  Send-StatusLine 20 $reset
  $app = Start-Tauri
  Assert (Wait-For 30 { -not (Test-Path $cache) }) 'the next start removed the cache'
  Stop-App $app
}

if ($Part -eq 'shortcuts') {
  Write-Host '--- A user who has moved to the Tauri build'
  Save-Download
  Invoke-Setup $downloaded '--updated /S' $oldDir
  Assert-HandedOver

  Write-Host '--- An update that finishes it brings back no shortcut that the user removed'
  Install-Electron
  Remove-Item $shortcut, $desktopLink
  Start-Electron
  # Electron writes it once in each run (EnsureShortcut), so remove it after that.
  Assert (Wait-For 30 { (Test-Path $shortcut) -and (Get-Shortcut $shortcut).Target -eq $oldExe }) '0.1.4 itself made its Start menu entry again'
  Remove-Item $shortcut
  Start-Sleep -Seconds 2
  Assert (-not (Test-Path $shortcut)) 'there is no Start menu entry right before the setup'
  Invoke-Setup $setup '/P /UPDATE'
  Assert (-not (Test-Path $oldDir)) 'the folder of 0.1.4 is gone'
  Assert (-not (Test-Path $shortcut)) 'there is still no Start menu entry'
  Assert (-not (Test-Path $desktopLink)) 'there is still no desktop shortcut'

  Write-Host '--- A setup that the user runs finishes it too'
  Install-Electron
  Invoke-Setup $setup '/P'
  Assert-HandedOver
  Assert ((Get-LoginCommand) -ceq "`"$exe`"") 'the login entry starts the Tauri app'
}

Assert (-not $other.HasExited) 'the other Token Huddle.exe is still open'
Stop-App $other
