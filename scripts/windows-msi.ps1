<#
.SYNOPSIS
  Builds PrzmTerm's Windows Installer package (packaging/windows/przmterm.wxs).

.DESCRIPTION
  Installs WiX Toolset 5.0.2 and its UI and Util extensions as .NET tools when
  they are missing, then builds the package from PrzmTerm.exe and przm.exe.

  The package's version is the executables' numeric version (see build.rs):
  1.0.0-rc.21 is 1.0.0.21 and 1.0.0 is 1.0.0.1000; a test build's
  "+test.85.0f122fd" is left out.

.EXAMPLE
  pwsh scripts/windows-msi.ps1 -Version 1.0.0-rc.21 -BinDir windows-bin -Output przmterm-1.0.0-rc.21-windows-x86_64.msi
#>
param(
  [Parameter(Mandatory = $true)] [string] $Version,
  [Parameter(Mandatory = $true)] [string] $BinDir,
  [Parameter(Mandatory = $true)] [string] $Output
)
$ErrorActionPreference = 'Stop'
$WixVersion = '5.0.2'
$Repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

function Get-NumericVersion([string] $Text) {
  $plain = ($Text -split '\+')[0]
  if ($plain -notmatch '^(\d+)\.(\d+)\.(\d+)(?:-(.+))?$') {
    throw "not a version: $Text"
  }
  $base = "$($Matches[1]).$($Matches[2]).$($Matches[3])"
  $pre = $Matches[4]
  $fourth = if (-not $pre) { 1000 }
            elseif ($pre -match '^rc\.(\d+)$') { [Math]::Min([int] $Matches[1], 999) }
            else { 0 }
  return "$base.$fourth"
}

if (-not (Get-Command wix -ErrorAction SilentlyContinue)) {
  dotnet tool install --global wix --version $WixVersion
  if ($LASTEXITCODE -ne 0) { throw "could not install WiX $WixVersion" }
  $env:PATH = "$env:PATH;$env:USERPROFILE\.dotnet\tools"
}
foreach ($ext in 'WixToolset.UI.wixext', 'WixToolset.Util.wixext') {
  if (-not (wix extension list -g | Select-String -SimpleMatch $ext)) {
    wix extension add -g "$ext/$WixVersion"
    if ($LASTEXITCODE -ne 0) { throw "could not add $ext $WixVersion" }
  }
}

$numeric = Get-NumericVersion $Version
$bin = (Resolve-Path $BinDir).Path
wix build (Join-Path $Repo 'packaging\windows\przmterm.wxs') `
  -arch x64 -culture en-US `
  -ext WixToolset.UI.wixext -ext WixToolset.Util.wixext `
  -d "Version=$numeric" -d "DisplayVersion=$Version" `
  -d "BinDir=$bin" -d "RepoDir=$Repo" `
  -o $Output
if ($LASTEXITCODE -ne 0) { throw "wix build failed" }
Write-Output "Built $Output (Windows Installer version $numeric)"
