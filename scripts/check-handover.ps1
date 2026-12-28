# Moves a real 0.1.4 (Electron) install to the Tauri build, started as 0.1.4's
# own updater starts it, and checks what the user has afterwards. Runs only in
# GitHub Actions. Build the setup first: npm run tauri:dist
. "$PSScriptRoot\installer-check.ps1"

$oldDir = "$env:LOCALAPPDATA\Programs\token-huddle"
$oldExe = "$oldDir\Token Huddle.exe"
$oldUninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\03d69dd4-444d-501f-93fc-56f85b5301e8'
$oldInstallKey = 'HKCU:\Software\03d69dd4-444d-501f-93fc-56f85b5301e8'
$clsidKey = 'HKCU:\Software\Classes\CLSID'
$desktopLink = "$([Environment]::GetFolderPath('Desktop'))\Token Huddle.lnk"
$bridge = "$env:APPDATA\Token Huddle\bridge"
$otherApp = "$env:RUNNER_TEMP\other\Token Huddle.exe"

# electron-updater (NsisUpdater.js) starts the setup with these arguments, from
# this folder, in the working folder of the app. test/latest-yml.test.js checks them.
$updaterArguments = '--updated /S --force-run'
$pending = "$env:LOCALAPPDATA\token-huddle-updater\pending"
$null = New-Item $pending -ItemType Directory -Force
Copy-Item $setup $pending
$downloaded = "$pending\$(Split-Path $setup -Leaf)"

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

Write-Host '--- No Electron install: the login entry of a portable copy stays as it is'
foreach ($key in $runKey, $approvedKey) { if (-not (Test-Path $key)) { $null = New-Item $key -Force } }
Set-Login '"C:\Portable\Token-Huddle-0.1.4-portable.exe"'
Set-ItemProperty $runKey -Name 'Another program' -Value 'another.exe'
Invoke-Setup $setup '/S'
Assert ((Get-LoginCommand) -eq '"C:\Portable\Token-Huddle-0.1.4-portable.exe"') 'the login entry is unchanged'
Assert (-not (Get-ProcessIn $dir)) 'the setup does not start the app by itself'
Remove-ItemProperty $runKey -Name $appId
Invoke-Setup "$dir\uninstall.exe" '/S'
Assert (Wait-For 60 { -not (Test-Path $uninstallKey) }) 'the Tauri build is uninstalled again'
Remove-Item $desktopLink -ErrorAction SilentlyContinue

Write-Host '--- A user of 0.1.4: settings, a Claude Code connection, "Start with Windows" and an alert'
Install-Electron
$null = New-Item $claude, (Split-Path $settingsFile) -ItemType Directory -Force
Remove-Item "$claude\*", $bridge -Recurse -Force -ErrorAction SilentlyContinue
Set-Content "$claude\settings.json" '{ "theme": "dark" }' -Encoding ascii
$settings = Get-Content "$root\test\fixtures\settings-0.1.4.json" -Raw | ConvertFrom-Json
$settings.instances = @(@{ key = 'claude'; provider = 'claude'; label = $null; enabled = $true; alerts = $true; options = @{ home = $claude } })
$settings | ConvertTo-Json -Depth 8 | Set-Content $settingsFile -Encoding ascii
# The Connect of 0.1.4: this file has not changed since.
& node -e "const [home, dataDir] = process.argv.slice(1); require('./src/main/providers/claude').connection.connect({ options: { home }, key: 'claude', dataDir, platform: 'win32' })" $claude $bridge
Assert ($LASTEXITCODE -eq 0) 'Claude Code is connected'
Set-Login "`"$oldExe`""
Set-ItemProperty $approvedKey -Name $appId -Value ([byte[]](2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)) -Type Binary

# Another program with the same file name, which must stay open.
$null = New-Item (Split-Path $otherApp) -ItemType Directory -Force
Add-Type -OutputType WindowsApplication -OutputAssembly $otherApp -TypeDefinition @'
static class Sleeper { static void Main() { System.Threading.Thread.Sleep(-1); } }
'@
$other = Start-Process $otherApp -PassThru
Add-Activator $otherApp

$reset = [DateTimeOffset]::UtcNow.AddHours(1).ToUnixTimeSeconds()
Send-StatusLine 91 $reset
Start-Electron
Assert (Wait-ForCard $reset) '0.1.4 showed an alert for the card'
Assert (Wait-For 30 { (Get-Shortcut $shortcut).Activator -and (Get-Activators $oldExe) }) '0.1.4 registered itself as the program to start for a click on it'
# As after a Start menu shortcut that was deleted and made again.
Add-Activator $oldExe

Write-Host '--- The handover, without the restart, so that no app writes to the files'
$before = Get-UserFiles
Write-Host $before
Invoke-Setup $downloaded '--updated /S' $oldDir
Assert (-not (Get-ProcessIn $oldDir)) '0.1.4 is closed'
Assert (-not $other.HasExited) 'the other Token Huddle.exe is still open'
Assert-HandedOver
Assert ((Get-UserFiles) -eq $before) 'settings, bridge files and Claude Code settings are byte for byte the same'
Assert ((Get-LoginCommand) -ceq "`"$exe`"") 'the login entry starts the Tauri app'
Assert ((Get-Item $runKey).GetValueKind($appId) -eq 'String') 'it is a REG_SZ value, as before'
Assert ((Get-ItemProperty $approvedKey).$appId[0] -eq 2) "Task Manager's switch for it is unchanged"
Assert ((Get-ItemProperty $runKey).'Another program' -eq 'another.exe') "another program's login entry is unchanged"
Assert ((Get-Shortcut $desktopLink).Target -eq $exe) 'the desktop shortcut starts the Tauri app'
Send-StatusLine 20 $reset

Write-Host '--- Back on 0.1.4, without a login entry and without the desktop shortcut'
Invoke-Setup "$dir\uninstall.exe" '/S /UPDATE'
Assert (Wait-For 60 { -not (Test-Path $uninstallKey) }) 'the Tauri build is uninstalled'
Install-Electron
Remove-ItemProperty $runKey -Name $appId
Remove-Item $desktopLink
Start-Electron

Write-Host '--- The handover as the updater of 0.1.4 does it'
Invoke-Setup $downloaded $updaterArguments $oldDir
Assert-HandedOver
Assert ($null -eq (Get-LoginCommand)) 'there is still no login entry'
Assert (-not (Test-Path $desktopLink)) 'the desktop shortcut that the user removed does not come back'
$app = Wait-For 30 { Get-ProcessIn $dir | Select-Object -First 1 }
Assert ($null -ne $app) 'the Tauri app started again'
$reset += 6 * 3600
Send-StatusLine 92 $reset
Assert (Wait-ForCard $reset) 'the status line updates the card of the Tauri app'
Assert (-not $app.HasExited) 'the Tauri app stays open'
Stop-App $app

Write-Host '--- Handovers that fail'
Invoke-Setup "$dir\uninstall.exe" '/S /UPDATE'
Assert (Wait-For 60 { -not (Test-Path $uninstallKey) }) 'the Tauri build is uninstalled'
Install-Electron
Set-Login "`"$oldExe`""
$oldFiles = @(Get-ChildItem $oldDir -Recurse -File).Count

# The old uninstaller would take the new app with it. 2: a setup that stopped itself.
Invoke-Setup $setup "/S /D=$oldDir\Token Huddle" -exitCode 2
Assert (-not (Test-Path $uninstallKey)) 'a setup into the folder of 0.1.4 installs nothing'
Assert (@(Get-ChildItem $oldDir -Recurse -File).Count -eq $oldFiles) 'and leaves 0.1.4 as it is'

$null = New-Item $dir -ItemType Directory -Force
$null = icacls $dir /deny "${env:USERNAME}:(OI)(CI)(W)"
Invoke-Setup $downloaded $updaterArguments $oldDir -exitCode 2
$null = icacls $dir /remove:d $env:USERNAME
Assert (-not (Get-ProcessIn $dir)) 'a setup that cannot write the new app starts nothing'
Assert (Test-Path $oldUninstallKey) 'Windows still lists 0.1.4'
Assert (@(Get-ChildItem $oldDir -Recurse -File).Count -eq $oldFiles) 'its files are all still there'
Assert ((Get-LoginCommand) -ceq "`"$oldExe`"") 'the login entry still starts it'
Assert ((Get-Shortcut $shortcut).Target -eq $oldExe) 'the Start menu entry still starts it'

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

Write-Host '--- An update of the Tauri build beside it does not touch 0.1.4'
Invoke-Setup $setup '/P /UPDATE'
Assert (Test-Path $oldExe) '0.1.4 is still there'

Write-Host '--- The next run of the setup finishes the handover'
$lock.Close()
Invoke-Setup $setup '/P'
Assert-HandedOver
Assert ((Get-LoginCommand) -ceq "`"$exe`"") 'the login entry starts the Tauri app'
Assert (-not $other.HasExited) 'the other Token Huddle.exe is still open'
Stop-App $other
