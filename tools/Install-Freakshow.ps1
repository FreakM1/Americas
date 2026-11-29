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
    [switch]$Quiet,
    [switch]$ForceD3D12,       # download Microsoft's Direct3D 12 runtime into bin\D3D12 even on Windows 11
    [switch]$SkipD3D12,        # never download it
    [switch]$D3D12DebugLayer   # also extract d3d12SDKLayers.dll (debug layer, optional)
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
    $d3d = Join-Path $root 'bin\D3D12'
    if (Test-Path -LiteralPath $d3d) { Remove-Item -LiteralPath $d3d -Recurse -Force; Say "Removed $d3d" }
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

# 1a. this PC: the game needs a CPU with AVX2 (Xbox Series code is built for it)
try {
    Add-Type -Namespace Freak -Name Cpu -MemberDefinition '[System.Runtime.InteropServices.DllImport("kernel32.dll")] public static extern bool IsProcessorFeaturePresent(uint feature);'
    if (-not [Freak.Cpu]::IsProcessorFeaturePresent(40)) {   # 40 = PF_AVX2_INSTRUCTIONS_AVAILABLE
        Write-Host 'WARNING: this CPU does not report AVX2 support. The game needs AVX2 (Intel Haswell 2013 / AMD Ryzen or newer) and will not start on this PC.'
    }
} catch { }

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
# 1c. MICROSOFT'S DIRECT3D 12 RUNTIME (bin\D3D12\D3D12Core.dll, the D3D12 Agility SDK). The game's shaders are shader model 6.6;
# Windows 10's own Direct3D 12 stops at 6.5, so there the game closes at once (breakpoint, code 0x80000003). The emulator asks Windows
# for this runtime when the file is beside it. Needed on Windows 10 (build < 22000) or with -ForceD3D12. Not in the repository: downloaded
# from nuget.org, the package and the DLL checked against the SHA-256 in tools\d3d12-runtime.txt, the DLL against Microsoft's signature.
function Install-D3D12Runtime {
    $cfg = @{}
    $cfgFile = Join-Path $here 'd3d12-runtime.txt'
    if (-not (Test-Path -LiteralPath $cfgFile)) { Write-Host "WARNING: $cfgFile is missing; Microsoft's Direct3D 12 runtime was not installed."; return }
    foreach ($line in Get-Content -LiteralPath $cfgFile) { if ($line -match '^\s*([a-z0-9_]+)\s*=\s*(\S+)\s*$') { $cfg[$Matches[1]] = $Matches[2].ToLower() } }
    $ver = $cfg['version']
    if ($ver -notmatch '^\d+\.\d+\.\d+$' -or $cfg['package_sha256'] -notmatch '^[0-9a-f]{64}$' -or $cfg['core_sha256'] -notmatch '^[0-9a-f]{64}$') {
        Write-Host "WARNING: $cfgFile is not valid; Microsoft's Direct3D 12 runtime was not installed."; return
    }
    $dir = Join-Path $root 'bin\D3D12'
    $coreDll = Join-Path $dir 'D3D12Core.dll'
    $layersDll = Join-Path $dir 'd3d12SDKLayers.dll'
    $haveCore = (Test-Path -LiteralPath $coreDll) -and ((Get-FileHash -Algorithm SHA256 -LiteralPath $coreDll).Hash.ToLower() -eq $cfg['core_sha256'])
    $needLayers = $D3D12DebugLayer -and $cfg['layers_sha256'] -match '^[0-9a-f]{64}$' -and -not ((Test-Path -LiteralPath $layersDll) -and ((Get-FileHash -Algorithm SHA256 -LiteralPath $layersDll).Hash.ToLower() -eq $cfg['layers_sha256']))
    if ($haveCore -and -not $needLayers) { Say "Microsoft's Direct3D 12 runtime $ver is already in bin\D3D12."; return }
    $url = "https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/$ver/microsoft.direct3d.d3d12.$ver.nupkg"
    Say "Windows 10 (or -ForceD3D12): downloading Microsoft's Direct3D 12 runtime $ver (about 22 MB) from nuget.org:`n  $url"
    $ProgressPreference = 'SilentlyContinue'
    $pkg = Join-Path $env:TEMP "freak-d3d12-$ver.nupkg"
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
        Invoke-WebRequest -Uri $url -OutFile $pkg -UseBasicParsing
        $got = (Get-FileHash -Algorithm SHA256 -LiteralPath $pkg).Hash.ToLower()
        if ($got -ne $cfg['package_sha256']) { throw "the downloaded package does not match the expected SHA-256 (expected $($cfg['package_sha256']), got $got); nothing was installed" }
        New-Item -ItemType Directory -Force $dir | Out-Null
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip = [IO.Compression.ZipFile]::OpenRead($pkg)
        try {
            # Only these entries, by exact name, written to fixed names inside $dir (an entry's own path is never used: no zip-slip).
            $wanted = @(@{ Entry = 'build/native/bin/x64/D3D12Core.dll'; Name = 'D3D12Core.dll'; Sha = $cfg['core_sha256']; Sign = $true })
            if ($D3D12DebugLayer -and $cfg['layers_sha256'] -match '^[0-9a-f]{64}$') { $wanted += @{ Entry = 'build/native/bin/x64/d3d12SDKLayers.dll'; Name = 'd3d12SDKLayers.dll'; Sha = $cfg['layers_sha256']; Sign = $true } }
            $wanted += @{ Entry = 'LICENSE.txt'; Name = 'microsoft-d3d12-license.txt'; Sha = ''; Sign = $false }
            foreach ($w in $wanted) {
                $entry = @($zip.Entries | Where-Object { $_.FullName -eq $w.Entry })
                if ($entry.Count -ne 1) { if ($w.Sha) { throw "the package has no $($w.Entry)" } else { continue } }
                $dest = Join-Path $dir $w.Name
                if ([IO.Path]::GetFullPath($dest) -ne (Join-Path ([IO.Path]::GetFullPath($dir)) $w.Name)) { throw "unsafe destination $dest" }
                $part = "$dest.part"
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry[0], $part, $true)
                if ($w.Sha) {
                    $h = (Get-FileHash -Algorithm SHA256 -LiteralPath $part).Hash.ToLower()
                    if ($h -ne $w.Sha) { Remove-Item -LiteralPath $part -Force; throw "$($w.Name) does not match the expected SHA-256 ($h); not kept" }
                }
                if ($w.Sign) {
                    $sig = Get-AuthenticodeSignature -LiteralPath $part
                    if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notlike 'CN=Microsoft Corporation,*') {
                        Remove-Item -LiteralPath $part -Force; throw "$($w.Name) is not validly signed by Microsoft ($($sig.Status)); not kept"
                    }
                }
                Move-Item -LiteralPath $part -Destination $dest -Force
                Say "  bin\D3D12\$($w.Name)"
            }
        } finally { $zip.Dispose() }
        Say "Microsoft's Direct3D 12 runtime $ver installed in bin\D3D12 (Microsoft's file and licence; not part of this repository)."
    } catch {
        Write-Host "WARNING: could not install Microsoft's Direct3D 12 runtime: $($_.Exception.Message)"
        Write-Host '         On Windows 10 the game will close at once without it. Run Install-Freakshow.cmd again with internet, or run it with -ForceD3D12.'
    } finally { Remove-Item -LiteralPath $pkg -Force -ErrorAction SilentlyContinue }
}
$winBuild = 0
try { $winBuild = [int](Get-CimInstance Win32_OperatingSystem).BuildNumber } catch { try { $winBuild = [Environment]::OSVersion.Version.Build } catch { } }
if ($SkipD3D12) { Say 'Skipping the Direct3D 12 runtime step (-SkipD3D12).' }
elseif ($ForceD3D12 -or ($winBuild -gt 0 -and $winBuild -lt 22000)) { Install-D3D12Runtime }
else { Say "Windows build ${winBuild}: its own Direct3D 12 is enough (Microsoft's runtime is only downloaded on Windows 10; use -ForceD3D12 to get it anyway)." }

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