<#
 Install-Freakshow.ps1: run by Install-Freakshow.cmd (double-click it).
 1. Checks that this folder sits INSIDE a complete game folder (next to game_scarlett_master.exe).
 2. Builds Play-Freak.exe from tools\Play-Freak.cs with the C# compiler that ships with Windows.
 3. Copies Play-Freak.exe next to the game files (optional switch) and creates the "GTA 6" shortcut on the desktop.
 Nothing of the game is copied, changed or deleted. -Uninstall removes the shortcut and the built exe.
#>
param(
    [string]$DesktopDir = [Environment]::GetFolderPath('Desktop'),
    [switch]$NoGameFolderCopy,
    [switch]$Uninstall,
    [switch]$Quiet
)
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path          # ...\freakshow\tools
$root = Split-Path -Parent $here                                   # ...\freakshow
$game = Split-Path -Parent $root                                   # game folder
function Say($m) { if (-not $Quiet) { Write-Host $m } }
$lnk = Join-Path $DesktopDir 'GTA 6.lnk'
$exeRoot = Join-Path $root 'Play-Freak.exe'
$exeGame = Join-Path $game 'Play-Freak.exe'

if ($Uninstall) {
    foreach ($f in $lnk, $exeRoot, $exeGame) { if (Test-Path -LiteralPath $f) { Remove-Item -LiteralPath $f -Force; Say "Removed $f" } }
    Say 'Uninstalled. The game files and this folder were not touched.'
    exit 0
}

# 1. place check
if (-not (Test-Path -LiteralPath (Join-Path $game 'game_scarlett_master.exe'))) {
    Write-Host "ERROR: game_scarlett_master.exe was not found in $game"
    Write-Host 'Put this whole folder (freakshow) INSIDE your game folder, next to game_scarlett_master.exe, then run this installer again.'
    Write-Host 'Freakshow does not include any game file: you need your own complete copy of the game.'
    exit 2
}
# files of the base download (from the torrent list); report anything missing so the person knows what to fix
$BaseFiles = @('Update.alignmentchunk','resources.pri','MicrosoftGame.Config','appxmanifest.xml','microsoft_gameconfig.bin','appdata0.rpf',
    'amd_fidelityfx_loader_xbox.dll','amd_fidelityfx_upscaler_xbox.dll','msvcp140_codecvt_ids.dll','msvcp140_1.dll','msvcp140_2.dll','msvcp140_atomic_wait.dll','msvcp140.dll',
    'vcruntime140_1.dll','vcruntime140.dll','vcomp140.dll','vccorlib140.dll','concrt140.dll','XCurl.dll','Bink2Scarlett.dll','XboxBvhBuilder.dll','libHttpClient.GDK.dll',
    'Catalog000.bin','script.rpf','common.rpf','textures.rpf','gameos.xvd','shaders.rpf','data.rpf','anim.rpf','packs.rpf','navmeshes.rpf','movies.rpf','audio.rpf','levels.rpf')
$missing = @($BaseFiles | Where-Object { -not (Test-Path -LiteralPath (Join-Path $game $_)) })
foreach ($d in 'pack','data') { if (-not (Test-Path -LiteralPath (Join-Path $game $d))) { $missing += "$d\" } }
if ($missing.Count -gt 0) {
    Write-Host 'WARNING: these files/folders of the game were not found next to this folder:'
    $missing | ForEach-Object { Write-Host "  - $_" }
    Write-Host 'The shortcut is still created, but the game will not start until your game folder is complete.'
}
if (-not (Test-Path -LiteralPath (Join-Path $root 'Play-Freak.cmd'))) { Write-Host 'ERROR: Play-Freak.cmd is missing from this folder.'; exit 2 }
if (-not (Test-Path -LiteralPath (Join-Path $root 'bin\freak-play.exe'))) {
    Write-Host 'NOTE: bin\freak-play.exe is not here yet. Build it first (tools\Build-Native.cmd) or copy it into bin\. The shortcut is still created.'
}

# 2. build Play-Freak.exe
$csc = Join-Path $env:windir 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (-not (Test-Path -LiteralPath $csc)) { $csc = Join-Path $env:windir 'Microsoft.NET\Framework\v4.0.30319\csc.exe' }
if (-not (Test-Path -LiteralPath $csc)) { Write-Host 'ERROR: the Windows C# compiler (.NET Framework 4) was not found.'; exit 3 }
$ico = @((Join-Path $root 'gta-vi-logo.ico'), (Join-Path $game 'GTA6ico.ico')) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
$args2 = @('/nologo', '/target:winexe', "/out:$exeRoot", '/reference:System.Windows.Forms.dll')
if ($ico) { $args2 += "/win32icon:$ico" }
$args2 += (Join-Path $here 'Play-Freak.cs')
& $csc @args2 | Out-Null
if (-not (Test-Path -LiteralPath $exeRoot)) { Write-Host 'ERROR: building Play-Freak.exe failed.'; exit 4 }
Say "Built $exeRoot"

# 3. copy next to the game files + shortcut
$target = $exeRoot
if (-not $NoGameFolderCopy) { Copy-Item -LiteralPath $exeRoot -Destination $exeGame -Force; $target = $exeGame; Say "Copied Play-Freak.exe to $game" }
$sh = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
$sh.TargetPath = $target
$sh.WorkingDirectory = Split-Path -Parent $target
$sh.Description = 'GTA 6 (Freakshow)'
if ($ico) { $sh.IconLocation = "$ico,0" }
$sh.Save()
Say "Shortcut created: $lnk"
Say 'Done. Open "GTA 6" from the desktop. The start screen appears first; the shaders are prepared before the game starts.'
exit 0