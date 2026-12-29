# Reads a shortcut, or points it to $Target. A process of its own for
# installer-check.ps1.
param([Parameter(Mandatory)][string] $Path, [string] $Target)

if ($Target) {
  $link = (New-Object -ComObject WScript.Shell).CreateShortcut($Path)
  $link.TargetPath = $Target
  $link.Save()
}
$item = (New-Object -ComObject Shell.Application).NameSpace((Split-Path $Path)).ParseName((Split-Path $Path -Leaf))
[pscustomobject]@{
  Target = $item.GetLink.Path
  AppId = $item.ExtendedProperty('System.AppUserModel.ID')
  Activator = $item.ExtendedProperty('System.AppUserModel.ToastActivatorCLSID')
} | ConvertTo-Json
