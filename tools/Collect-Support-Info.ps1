<#
 Collect-Support-Info.ps1: run by Collect-Support-Info.cmd (double-click it).
 Writes ONE text file on the desktop (Freakshow-support-info.txt) with what is needed to find out why the game does not start:
 Windows version, GPU(s) and driver, video memory, CPU (AVX2), RAM and page file, whether bin\D3D12 exists, the hash of the emulator exe,
 the first 60 and last 60 lines of logs\ultimo.log and logs\config.txt, and the key lines of the log.
 Personal data is removed: your Windows user folder / user name is replaced by <user> and the PC name by <pc>. Nothing is sent anywhere:
 you look at the file, then send it yourself. Nothing of the game is read.
#>
param(
    [string]$OutDir = [Environment]::GetFolderPath('Desktop'),
    [string]$OutName = 'Freakshow-support-info.txt'
)
$ErrorActionPreference = 'Continue'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path          # ...\freakshow\tools
$root = Split-Path -Parent $here                                   # ...\freakshow
$out = New-Object System.Collections.Generic.List[string]
function Add-Line([string]$s = '') { [void]$out.Add($s) }
function Add-Head([string]$s) { Add-Line ''; Add-Line ('==== ' + $s + ' ====') }
function Try-Do([string]$what, [scriptblock]$code) { try { & $code } catch { Add-Line ("(${what}: could not read: " + $_.Exception.Message + ')') } }

Add-Line 'Freakshow support info'
Add-Line ('Collected: ' + (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'))

Add-Head 'Windows'
Try-Do 'Windows' {
    $os = Get-CimInstance Win32_OperatingSystem
    $ubr = ''
    try { $ubr = '.' + (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' -ErrorAction Stop).UBR } catch { }
    $disp = ''
    try { $disp = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' -ErrorAction Stop).DisplayVersion } catch { }
    Add-Line ('Caption : ' + $os.Caption)
    Add-Line ('Version : ' + $os.Version + $ubr + '  (build ' + $os.BuildNumber + ', ' + $disp + ')')
    Add-Line ('Arch    : ' + $os.OSArchitecture)
    $build = [int]$os.BuildNumber
    if ($build -lt 22000) { Add-Line 'Note    : Windows 10 (build < 22000): the game needs Microsoft''s Direct3D 12 runtime in bin\D3D12 (Install-Freakshow.cmd downloads it).' }
    Add-Line ('Language: ' + (Get-Culture).Name)
}

Add-Head 'GPU(s)'
Try-Do 'GPU' {
    $classKey = 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}'
    $mem = @{}
    try {
        foreach ($k in Get-ChildItem $classKey -ErrorAction Stop | Where-Object { $_.PSChildName -match '^\d{4}$' }) {
            $p = Get-ItemProperty $k.PSPath -ErrorAction SilentlyContinue
            $q = $p.'HardwareInformation.qwMemorySize'
            if ($p.DriverDesc -and $q) { $mem[[string]$p.DriverDesc] = [int64]$q }
        }
    } catch { }
    foreach ($g in Get-CimInstance Win32_VideoController) {
        $vram = ''
        if ($mem.ContainsKey([string]$g.Name)) { $vram = ('{0:N0} MB (registry)' -f ($mem[[string]$g.Name] / 1MB)) }
        elseif ($g.AdapterRAM) { $vram = ('{0:N0} MB (WMI, capped at 4 GB)' -f ($g.AdapterRAM / 1MB)) }
        else { $vram = 'unknown' }
        Add-Line ('Name    : ' + $g.Name)
        Add-Line ('Driver  : ' + $g.DriverVersion + '  date ' + $g.DriverDate)
        Add-Line ('VRAM    : ' + $vram)
        Add-Line ('Status  : ' + $g.Status + '   Resolution: ' + $g.CurrentHorizontalResolution + 'x' + $g.CurrentVerticalResolution)
        Add-Line ''
    }
}

Add-Head 'CPU'
Try-Do 'CPU' {
    $cpu = @(Get-CimInstance Win32_Processor)[0]
    Add-Line ('Name    : ' + ($cpu.Name -replace '\s+', ' ').Trim())
    Add-Line ('Cores   : ' + $cpu.NumberOfCores + '  logical: ' + $cpu.NumberOfLogicalProcessors)
    $avx2 = 'unknown'
    try {
        Add-Type -Namespace Freak -Name CpuInfo -MemberDefinition '[System.Runtime.InteropServices.DllImport("kernel32.dll")] public static extern bool IsProcessorFeaturePresent(uint feature);'
        $avx2 = if ([Freak.CpuInfo]::IsProcessorFeaturePresent(40)) { 'YES' } else { 'NO  (the game cannot run without AVX2)' }
    } catch { }
    Add-Line ('AVX2    : ' + $avx2)
}

Add-Head 'Memory and page file'
Try-Do 'memory' {
    $cs = Get-CimInstance Win32_ComputerSystem
    $os = Get-CimInstance Win32_OperatingSystem
    Add-Line ('RAM     : {0:N1} GB total, {1:N1} GB free now' -f ($cs.TotalPhysicalMemory / 1GB), ($os.FreePhysicalMemory * 1KB / 1GB))
    Add-Line ('Page file managed by Windows: ' + $cs.AutomaticManagedPagefile)
    foreach ($pf in @(Get-CimInstance Win32_PageFileUsage)) {
        Add-Line ('Page file: {0}  allocated {1:N0} MB, in use {2:N0} MB, peak {3:N0} MB' -f $pf.Name, $pf.AllocatedBaseSize, $pf.CurrentUsage, $pf.PeakUsage)
    }
    foreach ($pf in @(Get-CimInstance Win32_PageFileSetting -ErrorAction SilentlyContinue)) {
        Add-Line ('Page file setting: {0}  initial {1} MB, maximum {2} MB' -f $pf.Name, $pf.InitialSize, $pf.MaximumSize)
    }
}

Add-Head 'Emulator files'
Try-Do 'files' {
    $exe = Join-Path $root 'bin\freak-play.exe'
    if (Test-Path -LiteralPath $exe) {
        $i = Get-Item -LiteralPath $exe
        $h = (Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash.ToLower()
        $want = ''
        $hf = Join-Path $here 'release-hash.txt'
        if (Test-Path -LiteralPath $hf) { $want = ((Get-Content -LiteralPath $hf -TotalCount 1) -replace '\s', '').ToLower() }
        Add-Line ('bin\freak-play.exe: {0:N0} bytes, modified {1}' -f $i.Length, $i.LastWriteTime.ToString('yyyy-MM-dd HH:mm'))
        Add-Line ('  SHA-256 : ' + $h)
        Add-Line ('  release : ' + $(if ($want -and $want -eq $h) { 'same as tools\release-hash.txt' } elseif ($want) { 'DIFFERENT from tools\release-hash.txt (' + $want + ')' } else { 'no release hash file' }))
    } else { Add-Line 'bin\freak-play.exe: MISSING' }
    $d3d = Join-Path $root 'bin\D3D12'
    if (Test-Path -LiteralPath $d3d) {
        Add-Line 'bin\D3D12 : present'
        foreach ($f in Get-ChildItem -LiteralPath $d3d -File) {
            $v = ''
            try { $v = $f.VersionInfo.FileVersion } catch { }
            Add-Line ('  {0}  {1:N0} bytes  version {2}' -f $f.Name, $f.Length, $v)
        }
    } else { Add-Line 'bin\D3D12 : NOT present (normal on Windows 11; on Windows 10 run Install-Freakshow.cmd again)' }
    $sys = Join-Path $env:windir 'System32\D3D12Core.dll'
    if (Test-Path -LiteralPath $sys) { Add-Line ('Windows'' own D3D12Core.dll: version ' + (Get-Item -LiteralPath $sys).VersionInfo.FileVersion) } else { Add-Line 'Windows'' own D3D12Core.dll: not found' }
    Add-Line ('Game exe found next to this folder: ' + (Test-Path -LiteralPath (Join-Path (Split-Path -Parent $root) 'game_scarlett_master.exe')))
}

function Add-Excerpt([string]$title, [string]$path, [int]$first, [int]$last) {
    Add-Head $title
    if (-not (Test-Path -LiteralPath $path)) { Add-Line '(file not found)'; return }
    $lines = @(Get-Content -LiteralPath $path -Encoding UTF8 -ErrorAction SilentlyContinue | ForEach-Object {
        $l = [regex]::Replace([string]$_, '\x1b\[[0-9;]*m', '')
        if ($l.Length -gt 400) { $l.Substring(0, 400) + ' ...' } else { $l }
    })
    Add-Line ('(' + $lines.Count + ' lines in the file)')
    if ($lines.Count -le ($first + $last)) { $lines | ForEach-Object { Add-Line $_ }; return }
    Add-Line ('-- first ' + $first + ' lines --')
    $lines | Select-Object -First $first | ForEach-Object { Add-Line $_ }
    Add-Line ('-- ... ' + ($lines.Count - $first - $last) + ' lines left out ... --')
    Add-Line ('-- last ' + $last + ' lines --')
    $lines | Select-Object -Last $last | ForEach-Object { Add-Line $_ }
}
$log = Join-Path $root 'logs\ultimo.log'
Add-Head 'Key lines of logs\ultimo.log (errors, Direct3D 12, shader model)'
Try-Do 'key lines' {
    if (Test-Path -LiteralPath $log) {
        $k = @(Get-Content -LiteralPath $log -Encoding UTF8 -ErrorAction SilentlyContinue | ForEach-Object { [regex]::Replace([string]$_, '\x1b\[[0-9;]*m', '') } |
            Where-Object { $_ -match 'host Direct3D 12|shader model|ERROR|WARN|panick|exited with code|no host D3D12|device removed|AVX2' } | Select-Object -First 25)
        if ($k.Count -eq 0) { Add-Line '(none)' } else { $k | ForEach-Object { Add-Line ($(if ($_.Length -gt 400) { $_.Substring(0, 400) + ' ...' } else { $_ })) } }
    } else { Add-Line '(no log yet: the game was never started from this folder)' }
}
Try-Do 'ultimo.log' { Add-Excerpt 'logs\ultimo.log' $log 60 60 }
Try-Do 'config.txt' { Add-Excerpt 'logs\config.txt' (Join-Path $root 'logs\config.txt') 60 60 }

# --- remove personal data: user profile folder, user name, PC name ---
$text = ($out -join "`r`n")
$profileDir = [string]$env:USERPROFILE
if ($profileDir) { $text = [regex]::Replace($text, [regex]::Escape($profileDir), '<user>', 'IgnoreCase') ; $text = [regex]::Replace($text, [regex]::Escape($profileDir.Replace('\', '/')), '<user>', 'IgnoreCase') }
$text = [regex]::Replace($text, '(?i)([A-Z]:[\\/]+Users[\\/]+)[^\\/\s"'']+', '${1}<user>')
if ($env:USERNAME -and $env:USERNAME.Length -ge 3) { $text = [regex]::Replace($text, [regex]::Escape($env:USERNAME), '<user>', 'IgnoreCase') }
if ($env:COMPUTERNAME -and $env:COMPUTERNAME.Length -ge 3) { $text = [regex]::Replace($text, [regex]::Escape($env:COMPUTERNAME), '<pc>', 'IgnoreCase') }

$dest = Join-Path $OutDir $OutName
try {
    [IO.File]::WriteAllText($dest, $text, (New-Object Text.UTF8Encoding($true)))
    Write-Host ''
    Write-Host "Done. Support info saved in: $dest"
    Write-Host 'Open it and look: your user name and folders were replaced by <user>. Then send that one file.'
} catch {
    Write-Host ('ERROR: could not write ' + $dest + ': ' + $_.Exception.Message)
    exit 1
}
exit 0
