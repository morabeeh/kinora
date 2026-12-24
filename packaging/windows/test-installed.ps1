# Tests an installed Kinora (CI: after `kinora-<version>-setup.exe /S`), like a fresh PC would:
#  1. every DLL that kinora.exe and the shipped DLLs import (normal and delay-loaded) is in
#     the install folder or is part of Windows (System32, API sets `api-ms-win-*`/`ext-ms-*`);
#     the Visual C++ runtime does NOT count as part of Windows (a fresh PC may lack it);
#  2. a JPEG XL and a HEIC photo render (`--bench-startup`);
#  3. a video plays: the log shows "video first frame";
#  4. without the bundled Vulkan loader (on a PC with no Vulkan driver, i.e. no system
#     vulkan-1.dll): Kinora still starts and shows photos, and a video gives a normal
#     "video library could not be loaded" error instead of a crash. Skipped where Windows
#     has its own vulkan-1.dll (it would be used instead).
# Usage: pwsh test-installed.ps1 -InstallDir "C:\Program Files\Kinora" -TestData <test_data>
param(
  [Parameter(Mandatory)] [string] $InstallDir,
  [Parameter(Mandatory)] [string] $TestData
)
$ErrorActionPreference = 'Stop'
$exe = Join-Path $InstallDir 'kinora.exe'

# --- 1. Imports.
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vs = & $vswhere -latest -property installationPath
$tools = Get-ChildItem "$vs\VC\Tools\MSVC" | Sort-Object Name | Select-Object -Last 1
$dumpbin = "$($tools.FullName)\bin\Hostx64\x64\dumpbin.exe"
$system = "$env:WINDIR\System32"
$vcRuntime = '^(vcruntime|msvcp|concrt|vccorlib|vcomp)\d+(_\w+)?\.dll$'
$missing = @()
foreach ($file in Get-ChildItem $InstallDir -Recurse -Include *.exe, *.dll) {
  $deps = & $dumpbin /nologo /dependents $file.FullName |
    Where-Object { $_ -match '^\s+(\S+\.dll)\s*$' } | ForEach-Object { $Matches[1] }
  foreach ($dep in $deps) {
    if ($dep -match '^(api|ext)-ms-') { continue }             # API sets, resolved by Windows
    if (Test-Path (Join-Path $InstallDir $dep)) { continue }   # shipped with Kinora
    if ($dep -notmatch $vcRuntime -and (Test-Path (Join-Path $system $dep))) { continue }
    $missing += "$($file.Name) -> $dep"
  }
}
if ($missing) {
  $missing | ForEach-Object { Write-Host "  $_" }
  throw "imports that are neither shipped nor part of Windows"
}
Write-Host "PASS: every import of the shipped EXE/DLLs is in the install folder or part of Windows"

function Start-Kinora([string[]] $arguments, [string] $config) {
  $env:KINORA_CONFIG_DIR = $config
  New-Item -ItemType Directory -Force $config | Out-Null
  return Start-Process $exe -ArgumentList $arguments -PassThru
}
function Read-Log([string] $config) {
  $logs = Get-ChildItem (Join-Path $config 'logs') -Filter *.log -ErrorAction SilentlyContinue
  if (-not $logs) { return '' }
  return ($logs | ForEach-Object { Get-Content $_.FullName -Raw }) -join "`n"
}
function Test-Photos([string] $label) {
  foreach ($photo in 'photo.jxl', 'photo.heic') {
    $config = Join-Path $env:RUNNER_TEMP "kinora-$label-$photo"
    $p = Start-Kinora @('--bench-startup', '--new-window', '--renderer=software', "`"$TestData\images\$photo`"") $config
    if (-not $p.WaitForExit(90000)) { $p.Kill(); throw "$label`: kinora did not finish with $photo" }
    if ($p.ExitCode -ne 0) { throw "$label`: kinora failed on $photo (exit $($p.ExitCode))" }
    $log = Read-Log $config
    if ($log -notmatch 'BENCH first pixel') { Write-Host $log; throw "$label`: no first pixel for $photo" }
    if ($log -match 'decode failed') { Write-Host $log; throw "$label`: $photo did not decode" }
  }
  Write-Host "PASS ($label): JPEG XL and HEIC render"
}
# Plays the clip for a while, then closes the window like a user. Returns the log.
function Test-Video([string] $label) {
  $config = Join-Path $env:RUNNER_TEMP "kinora-$label-video"
  $p = Start-Kinora @('--new-window', '--renderer=software', "`"$TestData\videos\clip.mp4`"") $config
  Start-Sleep -Seconds 15
  if ($p.HasExited) { Write-Host (Read-Log $config); throw "$label`: kinora exited while opening a video (exit $($p.ExitCode))" }
  $null = $p.CloseMainWindow()
  if (-not $p.WaitForExit(15000)) { $p.Kill() }
  Start-Sleep -Seconds 1
  return Read-Log $config
}

# --- 2./3. With everything installed.
Test-Photos 'installed'
$log = Test-Video 'installed'
if ($log -notmatch 'video first frame') { Write-Host $log; throw 'installed: the video never showed a frame' }
$backend = [regex]::Match($log, 'video backend started.*').Value
Write-Host "PASS (installed): a video plays ($backend)"

# --- 4. Without the bundled Vulkan loader.
$loader = Join-Path $InstallDir 'vulkan-1.dll'
if (Test-Path (Join-Path $system 'vulkan-1.dll')) {
  Write-Host "note: Windows has its own vulkan-1.dll here; the no-loader check runs on the windows-2022 job"
} else {
  Write-Host "no system vulkan-1.dll on this machine (like a PC without a Vulkan driver)"
  $kept = "$loader.off"
  Move-Item $loader $kept
  try {
    Test-Photos 'no-vulkan-loader'
    $log = Test-Video 'no-vulkan-loader'
    if ($log -notmatch 'the video library could not be loaded') { Write-Host $log; throw 'no-vulkan-loader: expected the "video library could not be loaded" error' }
    Write-Host "PASS (no-vulkan-loader): Kinora starts, shows photos, and reports video as unavailable instead of crashing"
  } finally {
    Move-Item $kept $loader
  }
}
