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

# 1b. EMULATOR EXE (bin\freak-play.exe): use it if present; otherwise download the shared release (SHA-256 checked) or build it
$emu = Join-Path $root 'bin\freak-play.exe'
if (-not (Test-Path -LiteralPath $emu)) {
    $hashFile = Join-Path $here 'release-hash.txt'
    $url = 'https://github.com/FreakM1/Americas/releases/latest/download/freak-play.exe'
    $want = ''
    if (Test-Path -LiteralPath $hashFile) { $want = ((Get-Content -LiteralPath $hashFile -TotalCount 1) -replace '\s', '').ToLower() }
    $done = $false
    if ($want -match '^[0-9a-f]{64}$') {
        Say "bin\freak-play.exe is missing. Downloading the released build:`n  $url"
        try {
            [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
            $tmpExe = Join-Path $env:TEMP 'freak-play-download.exe'
            Invoke-WebRequest -Uri $url -OutFile $tmpExe -UseBasicParsing
            $got = (Get-FileHash -Algorithm SHA256 -LiteralPath $tmpExe).Hash.ToLower()
            if ($got -eq $want) {
                New-Item -ItemType Directory -Force (Join-Path $root 'bin') | Out-Null
                Move-Item -LiteralPath $tmpExe -Destination $emu -Force
                Say 'Downloaded and verified bin\freak-play.exe (SHA-256 matches).'
                $done = $true
            } else {
                Remove-Item -LiteralPath $tmpExe -Force
                Write-Host "WARNING: the downloaded file does not match the expected SHA-256 and was deleted (expected $want, got $got)."
            }
        } catch { Write-Host "WARNING: could not download the build: $($_.Exception.Message)" }
    }
    if (-not $done -and (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Say 'Rust (cargo) found: building the emulator from source (a few minutes)...'
        & cmd /c "`"$(Join-Path $here 'Build-Release.cmd')`""
        $built = Join-Path $root 'release\freak-play.exe'
        if (Test-Path -LiteralPath $built) { New-Item -ItemType Directory -Force (Join-Path $root 'bin') | Out-Null; Copy-Item -LiteralPath $built -Destination $emu -Force; $done = $true }
    }
    if (-not $done) {
        Write-Host 'NOTE: bin\freak-play.exe is still missing. Download freak-play.exe from the project Releases page into the bin folder,'
        Write-Host '      or install Rust and run tools\Build-Release.cmd. The shortcut is still created.'
    }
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
else { $sh.IconLocation = (Join-Path $game 'game_scarlett_master.exe') + ",0" }   # the game's own icon, read from YOUR game exe (nothing is copied)
$sh.Save()
Say "Shortcut created: $lnk"
Say 'Done. Open "GTA 6" from the desktop. The start screen appears first; the shaders are prepared before the game starts.'
exit 0