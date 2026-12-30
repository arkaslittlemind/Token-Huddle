# Installs, updates, upgrades and uninstalls the Tauri build and checks what
# each step leaves behind. It changes the Windows user it runs as (Start menu,
# uninstall entry, login entry, %LOCALAPPDATA%\Token Huddle), so it only runs
# on a throwaway GitHub Actions runner. Build the setup first: npm run dist
. "$PSScriptRoot\installer-check.ps1"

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

# A stand-in for the installed app that records how it is started. With --read
# it is another program instead, which reads a file for 5 seconds and exits 7.
$env:STARTS_LOG = "$env:RUNNER_TEMP\starts.log"
$recorder = "$env:RUNNER_TEMP\recorder.exe"
Add-Type -OutputType WindowsApplication -OutputAssembly $recorder -TypeDefinition @'
using System;
using System.IO;
static class Recorder {
  static int Main(string[] args) {
    if (args.Length == 2 && args[0] == "--read") {
      using (new FileStream(args[1], FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete)) {
        System.Threading.Thread.Sleep(5000);
      }
      return 7;
    }
    File.AppendAllText(Environment.GetEnvironmentVariable("STARTS_LOG"), string.Join(" ", args) + "\n");
    return 0;
  }
}
'@

# A Windows service that reads the app's file for 3 seconds. The setup cannot
# close a service: Tauri's check gives up when it finds one (#81).
$service = "$env:RUNNER_TEMP\reader-service.exe"
Add-Type -OutputType ConsoleApplication -OutputAssembly $service -ReferencedAssemblies System.ServiceProcess -TypeDefinition @'
using System;
using System.IO;
using System.ServiceProcess;
using System.Threading;
class Reader : ServiceBase {
  static string file;
  protected override void OnStart(string[] args) {
    var stream = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
    new Thread(() => {
      Thread.Sleep(3000);
      stream.Close();
      Stop();
    }).Start();
  }
  static void Main(string[] args) {
    file = args[0];
    Run(new Reader { ServiceName = "Reader", CanStop = false });
  }
}
'@
$null = New-Service Reader -BinaryPathName "`"$service`" `"$exe`""

# The uninstaller deletes the uninstall key, so a value added to it is gone
# afterwards exactly when the uninstaller ran.
function Set-Traps {
  Copy-Item $recorder $exe -Force
  Remove-Item $env:STARTS_LOG -ErrorAction SilentlyContinue
  Set-ItemProperty $uninstallKey -Name Probe -Value 1
}
function Test-Uninstalled { -not (Get-ItemProperty $uninstallKey -ErrorAction SilentlyContinue).Probe }
function Test-RealApp { (Get-FileHash $exe).Hash -ne (Get-FileHash $recorder).Hash }

# The programs that have $file open, as the Restart Manager lists them.
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class OpenFile {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct ProcessInfo {
    public int Id;
    public uint StartLow, StartHigh;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string Name;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string Service;
    public int Type;
    public uint Status;
    public uint Session;
    public int Restartable;
  }
  [DllImport("rstrtmgr", CharSet = CharSet.Unicode)]
  static extern int RmStartSession(out uint session, int flags, StringBuilder key);
  [DllImport("rstrtmgr", CharSet = CharSet.Unicode)]
  static extern int RmRegisterResources(uint session, uint files, string[] names, uint apps, IntPtr app, uint services, IntPtr service);
  [DllImport("rstrtmgr")]
  static extern int RmGetList(uint session, out uint needed, ref uint count, [In, Out] ProcessInfo[] list, out uint reasons);
  [DllImport("rstrtmgr")]
  static extern int RmEndSession(uint session);
  public static string By(string file) {
    uint session, needed, reasons, count = 20;
    int error = RmStartSession(out session, 0, new StringBuilder(64));
    if (error != 0) return "unknown, error " + error;
    try {
      var list = new ProcessInfo[count];
      error = RmRegisterResources(session, 1, new[] { file }, 0, IntPtr.Zero, 0, IntPtr.Zero);
      if (error == 0) error = RmGetList(session, out needed, ref count, list, out reasons);
      if (error != 0) return "unknown, error " + error;
      var names = new List<string>();
      for (int i = 0; i < count; i++) names.Add(list[i].Name + " (process " + list[i].Id + ")");
      return names.Count == 0 ? "no program that Windows lists" : string.Join(", ", names);
    } finally {
      RmEndSession(session);
    }
  }
}
'@

# Windows removes a file only when the last program that has it open closes it, so
# it can still be there for a moment. A file that stays was left behind (#81).
function Assert-Gone($file, $what) {
  if (Test-Path $file) {
    Write-Host "::warning::$file is still there, open in: $([OpenFile]::By($file))"
    if (-not (Wait-For 10 { -not (Test-Path $file) })) {
      Write-Host "After 10 s it is open in: $([OpenFile]::By($file))"
      Write-Host "Its folder has: $((Get-ChildItem (Split-Path $file) -Force).Name -join ', ')"
    }
  }
  Assert (-not (Test-Path $file)) $what
}

Wait-ForPackages
Write-Host '--- First install, beside a portable 0.1.4 that starts with Windows'
$portable = '"C:\Portable\Token-Huddle-0.1.4-portable.exe"'
if (-not (Test-Path $runKey)) { $null = New-Item $runKey -Force }
Set-ItemProperty $runKey -Name $appId -Value $portable
Invoke-Setup $setup '/S'
Assert (Test-Path $exe) "the app is in $dir"
Assert ((Get-LoginCommand) -eq $portable) 'the login entry of the portable copy is unchanged'
Assert (-not (Get-Process token-huddle -ErrorAction SilentlyContinue)) 'the setup does not start the app by itself'
Assert ((Get-ItemProperty $uninstallKey).DisplayVersion -eq $version) "Windows lists version $version"
$link = Get-Shortcut $shortcut
Assert ($link.AppId -eq $appId) "the Start menu shortcut carries the AppUserModelID $appId"
Assert ($link.Target -eq $exe) 'the Start menu shortcut starts the installed app'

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

Write-Host '--- An update while another program reads the file of the app'
Set-Traps
$reader = Start-Process $recorder "--read `"$exe`"" -PassThru
$null = $reader.Handle
Start-Sleep -Seconds 1
Assert (-not $reader.HasExited) 'the other program reads the file'
Invoke-Setup $setup '/P /UPDATE'
Assert (Test-RealApp) 'the update replaced the app'
Assert ($reader.WaitForExit(10000)) 'the other program ends'
Assert ($reader.ExitCode -eq 7) 'it ended by itself: the update did not close it'

# Silent: in passive mode the setup would wait for a click on its message.
Write-Host '--- An update that cannot write the app'
Set-Traps
$null = icacls $exe /deny "${env:USERNAME}:(WD)"
Invoke-Setup $setup '/S /UPDATE /R' -exitCode 2
$null = icacls $exe /remove:d $env:USERNAME
Assert (-not (Test-RealApp)) 'the old app is still there'
Assert (Wait-For 10 { Test-Path $env:STARTS_LOG }) 'and started again'

Write-Host '--- A silent setup while a Windows service reads the file of the app'
Set-Traps
Start-Service Reader
Invoke-Setup $setup '/S'
Assert (Test-RealApp) 'the setup replaced the app'
(Get-Service Reader).WaitForStatus('Stopped', '00:00:10')

Write-Host '--- A setup that uninstalls the old version before it installs'
Set-Traps
Invoke-Exe $setup '/P'
Assert (Test-RealApp) 'the setup replaced the app'
Assert (Test-Uninstalled) 'the setup ran the old uninstaller'
Assert (-not (Test-Path $env:STARTS_LOG)) 'the old uninstaller did not run the cleanup'
Assert-StillConnected

Write-Host '--- Uninstall, while a Windows service reads the file of the app'
Start-Service Reader
Invoke-Exe "$dir\uninstall.exe" '/S'
$deadline = (Get-Date).AddSeconds(60)
while ((Test-Path $uninstallKey) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
if (Test-Path $uninstallKey) {
  # Why it stopped, for example a program that Windows could not close (#81).
  $filter = @{ LogName = 'Application'; ProviderName = 'Microsoft-Windows-RestartManager'; StartTime = (Get-Date).AddMinutes(-2) }
  Get-WinEvent -FilterHashtable $filter -ErrorAction SilentlyContinue | Where-Object Id -notin 10000, 10001 |
    ForEach-Object { Write-Host "$($_.TimeCreated.ToString('HH:mm:ss.fff')) $($_.Message)" }
}
Assert (-not (Test-Path $uninstallKey)) 'the uninstall entry is gone'
Assert (-not (Test-Path $shortcut)) 'the Start menu shortcut is gone'
Assert-Gone $exe 'the app is gone'
Assert-LoginItemOff
Assert-Disconnected
Assert (Test-Path $settingsFile) "Token Huddle's own settings are kept"
