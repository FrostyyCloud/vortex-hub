# Instala o Vortex Hub 2 so para este usuario. Nao pede administrador e nao apaga a versao antiga.
$ErrorActionPreference = 'Stop'
$exe = Join-Path (Split-Path $PSScriptRoot) 'target\release\vortex-hub.exe'
if (-not (Test-Path $exe)) { $exe = Join-Path $PSScriptRoot 'vortex-hub.exe' }
if (Get-Process -Name 'Vortex Hub', 'vortex-hub' -ErrorAction SilentlyContinue) { Write-Output 'PARADO: feche o Vortex Hub e rode de novo.'; exit 1 }
$data = Join-Path $env:APPDATA 'Vortex Hub'
if (Test-Path "$data\vortex.db") {
  $bk = Join-Path $data ('backups\instalador-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
  New-Item -ItemType Directory -Force $bk | Out-Null
  Copy-Item "$data\vortex.db*" $bk
  Write-Output "copia dos dados: $bk"
}
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Vortex Hub 2'
New-Item -ItemType Directory -Force $dir | Out-Null
$app = Join-Path $dir 'Vortex Hub.exe'
Copy-Item $exe $app -Force
$sh = New-Object -ComObject WScript.Shell
$menu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$old = Join-Path $env:LOCALAPPDATA 'Programs\Vortex Hub\Vortex Hub.exe'
function Set-Link($file, $target) {
  $l = $sh.CreateShortcut($file)
  $l.TargetPath = $target; $l.WorkingDirectory = Split-Path $target; $l.IconLocation = "$target,0"; $l.Description = 'Vortex Hub'
  $l.Save()
}
Set-Link (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Vortex Hub.lnk') $app
Set-Link (Join-Path $menu 'Vortex Hub.lnk') $app
if (Test-Path $old) { Set-Link (Join-Path $menu 'Vortex Hub (antigo).lnk') $old }
Write-Output "instalado: $app"
