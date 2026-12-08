<#
.SYNOPSIS
  Installs, updates and removes PrzmTerm's Windows Installer package for the
  current user and for everyone, and over a copy of the old setup program.

.DESCRIPTION
  Run by CI on a disposable Windows machine, as an administrator: it really
  installs and removes PrzmTerm. The programs in the packages are copies of
  a Windows program (where.exe), newer than any PrzmTerm release so far, as
  a release's are newer than the last; nothing starts them.

  The last part first installs PrzmTerm with the old setup program, from the
  newest published release that has one (downloaded from GitHub).
#>
param([string] $Work = (Join-Path ([IO.Path]::GetTempPath()) 'przmterm-msi-test'))
$ErrorActionPreference = 'Stop'
$Repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$InnoKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{F7AD3D21-FD04-43AA-8D9B-C4E2522AB106}_is1'
$script:Failures = 0

function Check([bool] $Ok, [string] $What) {
  if ($Ok) { Write-Output "  ok    $What" }
  else { Write-Output "  FAIL  $What"; $script:Failures++ }
}

function Msi([string[]] $Arguments, [string] $Log) {
  $p = Start-Process msiexec.exe -ArgumentList ($Arguments + @('/qn', '/norestart', '/l*v', "`"$Log`"")) -Wait -PassThru
  if ($p.ExitCode -ne 0 -and $p.ExitCode -ne 3010) {
    Get-Content $Log -Tail 60
    throw "msiexec $($Arguments -join ' ') ended with $($p.ExitCode)"
  }
}

function Value([string] $Key, [string] $Name) {
  (Get-ItemProperty -Path $Key -Name $Name -ErrorAction SilentlyContinue).$Name
}

# The PATH entries naming $Dir, with or without the final \.
function PathEntries([string] $Key, [string] $Dir) {
  $path = Value $Key 'Path'
  if (-not $path) { return 0 }
  @($path -split ';' | Where-Object { $_.TrimEnd('\') -ieq $Dir.TrimEnd('\') }).Count
}

# Apps entries called PrzmTerm, for this user and for everyone.
function AppsEntries {
  $keys = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
          'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
          'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*'
  @(Get-ItemProperty $keys -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -eq 'PrzmTerm' })
}

New-Item -ItemType Directory -Force $Work | Out-Null
$bin = Join-Path $Work 'bin'
New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item "$env:WINDIR\System32\where.exe" (Join-Path $bin 'PrzmTerm.exe')
Copy-Item "$env:WINDIR\System32\where.exe" (Join-Path $bin 'przm.exe')
$v1 = Join-Path $Work 'przmterm-1.0.0-rc.21-windows-x86_64.msi'
$v2 = Join-Path $Work 'przmterm-1.0.0-rc.22-windows-x86_64.msi'
& (Join-Path $Repo 'scripts\windows-msi.ps1') -Version '1.0.0-rc.21' -BinDir $bin -Output $v1
& (Join-Path $Repo 'scripts\windows-msi.ps1') -Version '1.0.0-rc.22' -BinDir $bin -Output $v2

Write-Output 'Windows Installer validation (ICE)'
# ICE57 counts a shortcut kept by an HKMU value as mixing per-user and
# per-machine data: in a package for either, HKMU is HKCU or HKLM with the
# scope, as the shortcut's folder is.
wix msi validate -sice ICE57 $v1
Check ($LASTEXITCODE -eq 0) 'the package passes the ICE checks'

foreach ($scope in 'user', 'machine') {
  if ($scope -eq 'user') {
    $as = @('ALLUSERS=2', 'MSIINSTALLPERUSER=1')
    $dir = Join-Path $env:LOCALAPPDATA 'Programs\PrzmTerm'
    $hive = 'HKCU:'
    $envKey = 'HKCU:\Environment'
    $menu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\PrzmTerm.lnk'
    $desk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'PrzmTerm.lnk'
  } else {
    $as = @('ALLUSERS=1')
    $dir = Join-Path $env:ProgramFiles 'PrzmTerm'
    $hive = 'HKLM:'
    $envKey = 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
    $menu = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\PrzmTerm.lnk'
    $desk = Join-Path ([Environment]::GetFolderPath('CommonDesktopDirectory')) 'PrzmTerm.lnk'
  }

  Write-Output "For $scope`: install"
  Msi (@('/i', "`"$v1`"") + $as) (Join-Path $Work "$scope-1.log")
  Check (Test-Path (Join-Path $dir 'PrzmTerm.exe')) "PrzmTerm.exe in $dir"
  Check (Test-Path (Join-Path $dir 'przm.exe')) 'przm.exe next to it'
  Check (Test-Path (Join-Path $dir 'installed-by-msi.txt')) 'the note for the update'
  Check ((Value "$hive\Software\PrzmTerm" 'InstallDir') -ieq "$dir\") 'the folder recorded'
  Check ((PathEntries $envKey $dir) -eq 1) 'the folder in the PATH once'
  Check ((Value "$hive\Software\Classes\.przm" '(default)') -eq 'PrzmTerm.Bundle') '.przm opens in PrzmTerm'
  Check (Test-Path $menu) 'the Start menu shortcut'
  Check (-not (Test-Path $desk)) 'no desktop shortcut'
  Check ((AppsEntries).Count -eq 1) 'one entry in Apps'

  Write-Output "For $scope`: install without the PATH, with a desktop shortcut, then update"
  Msi (@('/x', "`"$v1`"") + $as) (Join-Path $Work "$scope-1b.log")
  Msi (@('/i', "`"$v1`"", 'ADDTOPATH=""', 'DESKTOPSHORTCUT=1') + $as) (Join-Path $Work "$scope-1c.log")
  Check ((PathEntries $envKey $dir) -eq 0) 'not in the PATH'
  Check (Test-Path $desk) 'a desktop shortcut'
  Msi (@('/i', "`"$v2`"") + $as) (Join-Path $Work "$scope-2.log")
  $entries = AppsEntries
  Check ($entries.Count -eq 1) 'still one entry in Apps'
  Check ($entries[0].DisplayVersion -eq '1.0.0.22') 'the newer version'
  Check ((Value "$hive\Software\PrzmTerm" 'InstallDir') -ieq "$dir\") 'the same folder'
  Check ((PathEntries $envKey $dir) -eq 0) 'still not in the PATH'
  Check (Test-Path $desk) 'the desktop shortcut kept'

  Write-Output "For $scope`: remove"
  Msi (@('/x', "`"$v2`"") + $as) (Join-Path $Work "$scope-3.log")
  Check (-not (Test-Path (Join-Path $dir 'PrzmTerm.exe'))) 'the programs gone'
  Check (-not (Test-Path "$hive\Software\PrzmTerm")) 'Software\PrzmTerm gone'
  Check ((PathEntries $envKey $dir) -eq 0) 'not in the PATH'
  Check (-not (Test-Path "$hive\Software\Classes\.przm")) '.przm no longer registered'
  Check (-not (Test-Path $menu)) 'no Start menu shortcut'
  Check (-not (Test-Path $desk)) 'no desktop shortcut'
  Check ((AppsEntries).Count -eq 0) 'no entry in Apps'
}

# Kept in a variable first: piped straight on, the list would go as one item.
$releases = Invoke-RestMethod 'https://api.github.com/repos/rodrigoprazim/przmterm/releases?per_page=30'
$oldSetup = $releases |
  Where-Object { -not $_.draft } |
  ForEach-Object { $_.assets } |
  Where-Object { $_.name -like '*-windows-x86_64-setup.exe' } |
  Select-Object -First 1
if (-not $oldSetup) { throw 'no published release has the old setup program' }
Write-Output "Over the old setup program ($($oldSetup.name), for the current user)"
$old = Join-Path $Work 'old-setup.exe'
Invoke-WebRequest -Uri $oldSetup.browser_download_url -OutFile $old
# Waits for the setup program alone: -Wait would wait for the PrzmTerm it
# starts as well.
$p = Start-Process $old -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER', '/TASKS=addtopath,desktopicon' -PassThru
$p.WaitForExit()
if ($p.ExitCode -ne 0) { throw "the old setup program ended with $($p.ExitCode)" }
# It starts PrzmTerm when it runs silently: an update.
Start-Sleep -Seconds 3
Get-Process PrzmTerm -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Seconds 1
$dir = Join-Path $env:LOCALAPPDATA 'Programs\PrzmTerm'
$desk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'PrzmTerm.lnk'
Check (Test-Path (Join-Path $dir 'unins000.exe')) 'the old setup program installed it'
Check (Test-Path "HKCU:\$InnoKey") 'its entry in Apps'
$oldVersion = (Get-Item (Join-Path $dir 'PrzmTerm.exe')).VersionInfo.FileVersion

Msi @('/i', "`"$v1`"", 'ALLUSERS=2', 'MSIINSTALLPERUSER=1') (Join-Path $Work 'inno-1.log')
Check ((Value 'HKCU:\Software\PrzmTerm' 'InstallDir') -ieq "$dir\") 'installed into the same folder'
Check (-not (Test-Path (Join-Path $dir 'unins000.exe'))) 'the old uninstaller gone'
Check (-not (Test-Path (Join-Path $dir 'unins000.dat'))) 'its data gone'
Check (-not (Test-Path "HKCU:\$InnoKey")) 'its entry in Apps gone'
Check ((AppsEntries).Count -eq 1) 'one entry in Apps'
$newVersion = (Get-Item (Join-Path $dir 'PrzmTerm.exe')).VersionInfo.FileVersion
Check ($newVersion -ne $oldVersion) "PrzmTerm.exe replaced ($oldVersion, now $newVersion)"
Check (Test-Path $desk) 'the desktop shortcut kept'
Write-Output "  info  the folder is in the PATH $(PathEntries 'HKCU:\Environment' $dir) time(s)"
Msi @('/x', "`"$v1`"", 'ALLUSERS=2', 'MSIINSTALLPERUSER=1') (Join-Path $Work 'inno-2.log')
Check (-not (Test-Path (Join-Path $dir 'PrzmTerm.exe'))) 'removed'
Check ((AppsEntries).Count -eq 0) 'no entry in Apps'
Write-Output "  info  the folder is in the PATH $(PathEntries 'HKCU:\Environment' $dir) time(s) after removal"
Write-Output "  info  left in the folder: $((Get-ChildItem $dir -ErrorAction SilentlyContinue | ForEach-Object Name) -join ', ')"

if ($script:Failures -gt 0) { throw "$script:Failures check(s) failed" }
Write-Output 'All checks passed.'
