<#
.SYNOPSIS
  Detecta o hardware do PC (somente leitura) e recomenda preset + variaveis de ambiente do launcher.

.DESCRIPTION
  PowerShell 5.1, Windows 10/11. NAO altera nenhuma configuracao do sistema.
  Le: CIM/WMI, registro (HKLM, so leitura), Get-PhysicalDisk/Get-Volume, e (se existir e for assinado pela
  NVIDIA) nvidia-smi em caminho fixo. dxdiag (binario da Microsoft em %windir%\System32) so e usado como
  ultimo recurso para a VRAM. Nada baixado, nada executado a partir da pasta do jogo.

  Modo padrao : resumo legivel em portugues.
  -Json       : JSON completo (detectado, perfis, recomendacao, opcoes por id, variaveis por NOME, motivos).
  -WriteEnv   : grava set "NAME=valor" (CRLF, ASCII) no caminho dado (formato do config\launcher-env.cmd).
  -Explain    : mostra a razao de cada escolha.
  -ExtraFile  : (testes) usa outro options-extra.json no lugar de launcher\options-extra.json.
  -Fake       : JSON (texto ou caminho de arquivo) que substitui partes da deteccao, para simulacao.
                Ex.: -Fake '{"gpus":[{"name":"AMD Radeon RX 7600","vram_gb":8}],"cpu":{"cores":6,"threads":12,"mhz":3600}}'
                Campos: cpu{name,vendor,cores,threads,mhz} ram_gb gpus[{name,vendor,vram_gb,driver,integrated}]
                        disk{type,fs,bus} python{installed,version} screen{width,height}

.EXAMPLE
  .\Detect-Hardware.ps1 -Explain
  .\Detect-Hardware.ps1 -Json
  .\Detect-Hardware.ps1 -WriteEnv "$env:TEMP\env-teste.cmd"
#>
[CmdletBinding()]
param(
    [switch]$Json,
    [string]$WriteEnv,
    [switch]$Explain,
    [string]$Fake,
    [string]$ExtraFile
)

$ErrorActionPreference = 'Stop'
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$FreakRoot = Split-Path -Parent $ScriptDir            # ...\freakshow
$GameDir   = Split-Path -Parent $FreakRoot            # pasta do jogo (pai do freakshow)
$OptionsPath = Join-Path $FreakRoot 'launcher\options.json'
$ExtraPath   = Join-Path $FreakRoot 'launcher\options-extra.json'
if ($ExtraFile) { $ExtraPath = $ExtraFile }   # so para testes

$Warnings = New-Object System.Collections.ArrayList
$Reasons  = New-Object System.Collections.ArrayList
function Add-Warn([string]$m)   { [void]$Warnings.Add($m) }
function Add-Reason([string]$m) { [void]$Reasons.Add($m) }

# ---------------------------------------------------------------- Fake
$FakeObj = $null
if ($Fake) {
    $txt = $Fake
    if (Test-Path -LiteralPath $Fake -PathType Leaf) { $txt = Get-Content -LiteralPath $Fake -Raw -Encoding UTF8 }
    try { $FakeObj = $txt | ConvertFrom-Json } catch { throw "Parametro -Fake nao e um JSON valido: $($_.Exception.Message)" }
}
function Get-FakeProp($obj, [string]$name) {
    if ($null -eq $obj) { return $null }
    $p = $obj.PSObject.Properties[$name]
    if ($p) { return $p.Value }
    return $null
}

# ---------------------------------------------------------------- Catalogo
function Read-Json([string]$path) {
    if (-not (Test-Path -LiteralPath $path)) { return $null }
    try { return (Get-Content -LiteralPath $path -Raw -Encoding UTF8 | ConvertFrom-Json) }
    catch { Add-Warn "Nao consegui ler $path : $($_.Exception.Message)"; return $null }
}
$Catalog = Read-Json $OptionsPath
if (-not $Catalog) { throw "options.json nao encontrado/ilegivel em $OptionsPath" }
$Extra = Read-Json $ExtraPath
$ExtraOpts = @()
if ($Extra) {
    if ($Extra -is [System.Array]) { $ExtraOpts = @($Extra) }
    elseif ($Extra.PSObject.Properties['options']) { $ExtraOpts = @($Extra.options) }
}
$ById = @{}
foreach ($o in $Catalog.options) { $ById[$o.id] = $o }
$ExtraById = @{}
foreach ($o in $ExtraOpts) { if ($o.id) { $ExtraById[$o.id] = $o; if (-not $ById.ContainsKey($o.id)) { $ById[$o.id] = $o } } }

# ---------------------------------------------------------------- Coleta (somente leitura)
function Get-CpuInfo {
    $r = [ordered]@{ name = 'Desconhecido'; vendor = 'Desconhecido'; cores = 0; threads = 0; mhz = 0 }
    try {
        $cpus = @(Get-CimInstance -ClassName Win32_Processor)
        if ($cpus.Count -gt 0) {
            $r.name = ($cpus[0].Name -replace '\s+', ' ').Trim()
            $m = $cpus[0].Manufacturer
            if ($m -match 'Intel') { $r.vendor = 'Intel' } elseif ($m -match 'AMD|Advanced Micro') { $r.vendor = 'AMD' } else { $r.vendor = "$m" }
            $r.cores   = [int](($cpus | Measure-Object NumberOfCores -Sum).Sum)
            $r.threads = [int](($cpus | Measure-Object NumberOfLogicalProcessors -Sum).Sum)
            $r.mhz     = [int](($cpus | Measure-Object MaxClockSpeed -Maximum).Maximum)
        }
    } catch { Add-Warn "CPU: falha ao consultar ($($_.Exception.Message))" }
    return $r
}

function Get-CpuGeneration($cpu) {
    $n = $cpu.name
    if ($cpu.vendor -eq 'Intel') {
        if ($n -match 'Core\(TM\)\s*Ultra') { return 'Core Ultra (Meteor Lake ou mais novo)' }
        if ($n -match 'i[3579]-(\d{4,5})') {
            $d = $Matches[1]
            if ($d.Length -eq 5) { $g = [int]$d.Substring(0, 2) } else { $g = [int]$d.Substring(0, 1) }
            $sfx = ''
            return ("{0}a geracao Intel (Core)" -f $g)
        }
        if ($n -match 'Xeon') { return 'Intel Xeon' }
        return 'Intel (geracao nao identificada)'
    }
    if ($cpu.vendor -eq 'AMD') {
        if ($n -match 'Ryzen\s*(?:AI\s*)?(?:[3579]|Threadripper)\s*(?:PRO\s*)?(\d{4})') {
            $s = [int]$Matches[1]; $fam = [int][math]::Floor($s / 1000)
            $zen = switch ($fam) { 1 {'Zen'} 2 {'Zen+'} 3 {'Zen 2'} 4 {'Zen 2 (APU)'} 5 {'Zen 3'} 6 {'Zen 3+'} 7 {'Zen 4'} 8 {'Zen 4'} 9 {'Zen 5'} default {'Zen (?)'} }
            return "Ryzen serie $($fam)000 ($zen)"
        }
        if ($n -match 'Ryzen') { return 'Ryzen (serie nao identificada)' }
        return 'AMD (geracao nao identificada)'
    }
    return 'Desconhecida'
}

function Get-RamGb {
    try {
        $b = (Get-CimInstance -ClassName Win32_ComputerSystem).TotalPhysicalMemory
        return [math]::Round([double]$b / 1GB, 1)
    } catch { Add-Warn "RAM: falha ao consultar"; return 0 }
}

function Convert-RegQword($v) {
    if ($null -eq $v) { return $null }
    if ($v -is [byte[]]) {
        $buf = New-Object byte[] 8
        [Array]::Copy($v, $buf, [math]::Min(8, $v.Length))
        return [BitConverter]::ToUInt64($buf, 0)
    }
    try { return [uint64]$v } catch { return $null }
}

function Get-RegistryVram([string]$name, [string]$pnp) {
    $base = 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}'
    $best = $null
    try {
        foreach ($k in (Get-ChildItem -LiteralPath $base -ErrorAction SilentlyContinue | Where-Object { $_.PSChildName -match '^\d{4}$' })) {
            $p = Get-ItemProperty -LiteralPath $k.PSPath -ErrorAction SilentlyContinue
            if (-not $p) { continue }
            $match = $false
            if ($p.DriverDesc -and $name -and ($p.DriverDesc -eq $name)) { $match = $true }
            if (-not $match -and $pnp -and $p.MatchingDeviceId -and ($pnp -like ("{0}*" -f $p.MatchingDeviceId))) { $match = $true }
            if (-not $match) { continue }
            $q = Convert-RegQword ($p.'HardwareInformation.qwMemorySize')
            if ($q -and $q -gt 0) { if (-not $best -or $q -gt $best) { $best = $q } }
        }
    } catch { }
    return $best
}

function Get-NvidiaSmi {
    # Somente em caminhos fixos e com assinatura valida da NVIDIA; nunca via PATH/pasta do jogo.
    $cands = @(
        (Join-Path $env:windir 'System32\nvidia-smi.exe'),
        (Join-Path $env:ProgramFiles 'NVIDIA Corporation\NVSMI\nvidia-smi.exe')
    )
    $res = @()
    foreach ($exe in $cands) {
        if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { continue }
        try {
            $sig = Get-AuthenticodeSignature -LiteralPath $exe
            if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'NVIDIA|Microsoft Windows Hardware Compatibility Publisher') { continue }
            $out = & $exe '--query-gpu=name,memory.total,driver_version' '--format=csv,noheader,nounits' 2>$null
            foreach ($line in @($out)) {
                $f = "$line".Split(',')
                if ($f.Count -ge 3) {
                    $mib = 0.0; [void][double]::TryParse($f[1].Trim(), [Globalization.NumberStyles]::Float, [Globalization.CultureInfo]::InvariantCulture, [ref]$mib)
                    $res += [pscustomobject]@{ name = $f[0].Trim(); mib = $mib; driver = $f[2].Trim() }
                }
            }
            if ($res.Count -gt 0) { break }
        } catch { }
    }
    return $res
}

function Get-DxdiagVram {
    # Ultimo recurso. Binario da Microsoft em System32; saida em arquivo temporario.
    $exe = Join-Path $env:windir 'System32\dxdiag.exe'
    if (-not (Test-Path -LiteralPath $exe)) { return @() }
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("dxdiag-" + [guid]::NewGuid().ToString('N') + '.txt')
    $res = @()
    try {
        $proc = Start-Process -FilePath $exe -ArgumentList @('/whql:off', '/t', $tmp) -PassThru -WindowStyle Hidden
        [void]$proc.WaitForExit(25000)
        $w = 0
        while (-not (Test-Path -LiteralPath $tmp) -and $w -lt 20) { Start-Sleep -Milliseconds 500; $w++ }
        Start-Sleep -Milliseconds 500
        if (Test-Path -LiteralPath $tmp) {
            $card = $null
            foreach ($line in (Get-Content -LiteralPath $tmp -ErrorAction SilentlyContinue)) {
                if ($line -match '^\s*Card name:\s*(.+)$') { $card = $Matches[1].Trim() }
                elseif ($line -match '^\s*Dedicated Memory:\s*([\d\.,]+)\s*MB' -and $card) {
                    $mb = [double](($Matches[1]) -replace ',', '')
                    $res += [pscustomobject]@{ name = $card; mib = $mb }
                    $card = $null
                }
            }
        }
    } catch { } finally { Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue }
    return $res
}

function Get-VendorFromName([string]$s) {
    if ($s -match 'NVIDIA|GeForce|Quadro|RTX|GTX|Tesla') { return 'NVIDIA' }
    if ($s -match 'AMD|ATI|Radeon|Advanced Micro') { return 'AMD' }
    if ($s -match 'Intel|Arc\b|UHD|Iris') { return 'Intel' }
    return 'Outro'
}

function Test-IntegratedGpu([string]$name, [string]$vendor) {
    switch ($vendor) {
        'Intel' { return -not ($name -match 'Arc.*\b[AB]\d{3}\b|Arc\(TM\)\s*[AB]\d{3}') }
        'AMD'   {
            if ($name -match '\bRX\b|Radeon\s*Pro|Radeon\s*VII|Vega\s*(56|64)\b|\bR[579]\s*\d{3}\b|Fury|\bW\d{4}\b') { return $false }
            return ($name -match 'Radeon.*Graphics|Vega|Radeon\(TM\)\s*Graphics|Radeon\s*Graphics')
        }
        default { return $false }
    }
}

function Convert-DriverVersion([string]$vendor, [string]$ver) {
    if (-not $ver) { return '' }
    if ($vendor -eq 'NVIDIA' -and $ver -match '^\d+\.\d+\.\d+\.\d+$') {
        $digits = ($ver -replace '\.', '')
        if ($digits.Length -ge 5) { $t = $digits.Substring($digits.Length - 5); return ('{0}.{1}' -f $t.Substring(0, 3), $t.Substring(3)) }
    }
    return $ver
}

function Get-GpuInfo {
    $list = @()
    $ctrls = @()
    try { $ctrls = @(Get-CimInstance -ClassName Win32_VideoController) } catch { Add-Warn "GPU: falha ao consultar Win32_VideoController" }
    $smi = $null
    foreach ($c in $ctrls) {
        $name = ("$($c.Name)" -replace '\s+', ' ').Trim()
        if (-not $name) { continue }
        if ($name -match 'Microsoft Basic|Remote Display|Virtual|Parsec|Citrix|Meta |Mirage|DisplayLink|Indirect') { continue }
        $vendor = Get-VendorFromName ("$name $($c.AdapterCompatibility)")
        $vram = $null; $src = ''
        $q = Get-RegistryVram $name $c.PNPDeviceID
        if ($q) { $vram = [double]$q / 1GB; $src = 'registro (qwMemorySize)' }
        $drv = "$($c.DriverVersion)"
        if ($vendor -eq 'NVIDIA') {
            if ($null -eq $smi) { $smi = @(Get-NvidiaSmi) }
            $m = $smi | Where-Object { $_.name -eq $name } | Select-Object -First 1
            if (-not $m -and $smi.Count -eq 1) { $m = $smi[0] }
            if ($m) {
                if (-not $vram) { $vram = $m.mib / 1024.0; $src = 'nvidia-smi' }
                elseif ([math]::Abs($vram - ($m.mib / 1024.0)) -gt 0.6) { Add-Warn "VRAM: registro ($([math]::Round($vram,2)) GB) e nvidia-smi ($([math]::Round($m.mib/1024.0,2)) GB) divergem; usando nvidia-smi."; $vram = $m.mib / 1024.0; $src = 'nvidia-smi' }
            }
        }
        if (-not $vram) {
            $ar = [double]$c.AdapterRAM
            if ($ar -gt 0 -and $ar -lt 4294967295) { $vram = $ar / 1GB; $src = 'Win32_VideoController.AdapterRAM' }
            else { $vram = $null }
        }
        $list += [pscustomobject]@{
            name = $name; vendor = $vendor; vram_gb = $vram; vram_source = $src; driver_raw = $drv
            pnp = "$($c.PNPDeviceID)"; adapter_ram_saturated = ([double]$c.AdapterRAM -ge 4294967295 -or [double]$c.AdapterRAM -eq 4GB)
            h = $c.CurrentHorizontalResolution; v = $c.CurrentVerticalResolution; hz = $c.CurrentRefreshRate
        }
    }
    # dxdiag so se alguma GPU ficou sem VRAM confiavel
    if (@($list | Where-Object { -not $_.vram_gb }).Count -gt 0) {
        $dx = @(Get-DxdiagVram)
        foreach ($g in ($list | Where-Object { -not $_.vram_gb })) {
            $m = $dx | Where-Object { $_.name -eq $g.name } | Select-Object -First 1
            if ($m -and $m.mib -gt 0) { $g.vram_gb = $m.mib / 1024.0; $g.vram_source = 'dxdiag' }
        }
    }
    foreach ($g in $list) {
        if (-not $g.vram_gb) { $g.vram_gb = 0; $g.vram_source = 'desconhecida'; Add-Warn "VRAM de '$($g.name)' nao pode ser determinada." }
    }
    return $list
}

function Get-ScreenInfo($gpus) {
    $r = [ordered]@{ width = 0; height = 0; refresh_hz = 0 }
    $g = $gpus | Where-Object { $_.h -and $_.v } | Select-Object -First 1
    if ($g) { $r.width = [int]$g.h; $r.height = [int]$g.v; if ($g.hz) { $r.refresh_hz = [int]$g.hz } }
    if ($r.width -eq 0) {
        try { Add-Type -AssemblyName System.Windows.Forms -ErrorAction Stop
              $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $r.width = $b.Width; $r.height = $b.Height } catch { }
    }
    return $r
}

function Get-DiskInfo([string]$path) {
    $r = [ordered]@{ path = $path; drive = ''; type = 'Desconhecido'; bus = ''; fs = 'Desconhecido'; model = '' }
    try {
        $full = (Resolve-Path -LiteralPath $path -ErrorAction Stop).ProviderPath
        if ($full -match '^([A-Za-z]):') {
            $dl = $Matches[1].ToUpper(); $r.drive = "$dl`:"
            try { $r.fs = (Get-Volume -DriveLetter $dl -ErrorAction Stop).FileSystem } catch {
                try { $r.fs = (Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='$dl`:'").FileSystem } catch { }
            }
            try {
                $part = Get-Partition -DriveLetter $dl -ErrorAction Stop
                $pd = Get-PhysicalDisk -ErrorAction Stop | Where-Object { $_.DeviceId -eq "$($part.DiskNumber)" } | Select-Object -First 1
                if ($pd) {
                    $r.model = "$($pd.FriendlyName)"; $r.bus = "$($pd.BusType)"
                    $mt = "$($pd.MediaType)"
                    if ($mt -eq 'SSD' -or $r.bus -eq 'NVMe') { $r.type = 'SSD' }
                    elseif ($mt -eq 'HDD') { $r.type = 'HDD' }
                    else { $r.type = 'Desconhecido' }
                }
            } catch { Add-Warn "Disco: Get-PhysicalDisk indisponivel ($($_.Exception.Message))" }
        } else { Add-Warn "Pasta do jogo em caminho de rede/UNC; tipo de disco desconhecido." }
    } catch { Add-Warn "Disco: falha ($($_.Exception.Message))" }
    return $r
}

function Get-PythonInfo {
    # Sem executar nada: so registro (PEP 514), py.exe do Windows e arquivos reais (ignora o atalho da Microsoft Store).
    $r = [ordered]@{ installed = $false; version = ''; path = ''; launcher_py = $false }
    $found = @()
    foreach ($root in 'HKCU:\SOFTWARE\Python\PythonCore', 'HKLM:\SOFTWARE\Python\PythonCore', 'HKLM:\SOFTWARE\WOW6432Node\Python\PythonCore') {
        try {
            foreach ($k in (Get-ChildItem -LiteralPath $root -ErrorAction Stop)) {
                if ($k.PSChildName -match '^3\.(\d+)') {
                    $ip = Get-ItemProperty -LiteralPath (Join-Path $k.PSPath 'InstallPath') -ErrorAction SilentlyContinue
                    $exe = $null
                    if ($ip) { if ($ip.ExecutablePath) { $exe = $ip.ExecutablePath } elseif ($ip.'(default)') { $exe = Join-Path $ip.'(default)' 'python.exe' } }
                    if ($exe -and (Test-Path -LiteralPath $exe)) { $found += [pscustomobject]@{ v = $k.PSChildName; p = $exe } }
                }
            }
        } catch { }
    }
    if ($found.Count -eq 0) {
        $dirs = @("$env:LOCALAPPDATA\Programs\Python", "$env:ProgramFiles\Python*", "${env:ProgramFiles(x86)}\Python*")
        foreach ($d in $dirs) {
            foreach ($e in (Get-ChildItem -Path (Join-Path $d 'Python3*\python.exe') -ErrorAction SilentlyContinue)) {
                $found += [pscustomobject]@{ v = $e.VersionInfo.ProductVersion; p = $e.FullName }
            }
        }
    }
    if ($found.Count -eq 0) {
        $cmd = Get-Command python.exe -ErrorAction SilentlyContinue | Where-Object { $_.Source -and $_.Source -notmatch '\\WindowsApps\\' } | Select-Object -First 1
        if ($cmd -and $cmd.Version.Major -ge 3) { $found += [pscustomobject]@{ v = "$($cmd.Version)"; p = $cmd.Source } }
    }
    $r.launcher_py = Test-Path -LiteralPath (Join-Path $env:windir 'py.exe')
    if ($found.Count -gt 0) { $f = $found | Select-Object -Last 1; $r.installed = $true; $r.version = "$($f.v)"; $r.path = $f.p }
    return $r
}

# ---------------------------------------------------------------- Deteccao (com overlay -Fake)
$cpu = Get-CpuInfo
$ram = Get-RamGb
$gpus = @(Get-GpuInfo)
$screen = Get-ScreenInfo $gpus
$disk = Get-DiskInfo $GameDir
$py = Get-PythonInfo

if ($FakeObj) {
    $fc = Get-FakeProp $FakeObj 'cpu'
    if ($fc) {
        foreach ($k in 'name', 'vendor', 'cores', 'threads', 'mhz') { $v = Get-FakeProp $fc $k; if ($null -ne $v) { $cpu[$k] = $v } }
        if (-not (Get-FakeProp $fc 'vendor')) { if ($cpu.name -match 'Intel') { $cpu.vendor = 'Intel' } elseif ($cpu.name -match 'AMD|Ryzen') { $cpu.vendor = 'AMD' } }
        if (-not (Get-FakeProp $fc 'threads')) { $cpu.threads = [int]$cpu.cores * 2 }
    }
    $fr = Get-FakeProp $FakeObj 'ram_gb'; if ($null -ne $fr) { $ram = [double]$fr }
    $fg = Get-FakeProp $FakeObj 'gpus'
    if ($fg) {
        $gpus = @()
        foreach ($g in @($fg)) {
            $nm = "$(Get-FakeProp $g 'name')"
            $vd = Get-FakeProp $g 'vendor'; if (-not $vd) { $vd = Get-VendorFromName $nm }
            $vr = Get-FakeProp $g 'vram_gb'; if ($null -eq $vr) { $vr = 0 }
            $dv = Get-FakeProp $g 'driver'
            $gpus += [pscustomobject]@{ name = $nm; vendor = $vd; vram_gb = [double]$vr; vram_source = 'simulado (-Fake)'; driver_raw = "$dv"
                                        pnp = ''; adapter_ram_saturated = $false; h = 0; v = 0; hz = 0; fake_integrated = (Get-FakeProp $g 'integrated') }
        }
    }
    $fd = Get-FakeProp $FakeObj 'disk'
    if ($fd) { foreach ($k in 'type', 'fs', 'bus') { $v = Get-FakeProp $fd $k; if ($null -ne $v) { $disk[$k] = $v } } }
    $fp = Get-FakeProp $FakeObj 'python'
    if ($null -ne $fp) {
        if ($fp -is [bool]) { $py.installed = $fp }
        else { $i = Get-FakeProp $fp 'installed'; if ($null -ne $i) { $py.installed = [bool]$i }; $pv = Get-FakeProp $fp 'version'; if ($pv) { $py.version = "$pv" } }
    }
    $fs = Get-FakeProp $FakeObj 'screen'
    if ($fs) { $w = Get-FakeProp $fs 'width'; $h = Get-FakeProp $fs 'height'; if ($w) { $screen.width = [int]$w }; if ($h) { $screen.height = [int]$h } }
}

# ---------------------------------------------------------------- Classificacao
function Get-GpuTierByName($g) {
    $n = $g.name
    if ($g.integrated) { return 'fraca' }
    switch ($g.vendor) {
        'NVIDIA' {
            if ($n -match '(?:RTX|GTX|GT)\s*(?:PRO\s*)?(\d{3,4})') {
                $num = [int]$Matches[1]
                if ($num -ge 1000) {
                    $m = $num % 100
                    if ($m -ge 70) { return 'forte' } elseif ($m -ge 60) { return 'media' } else { return 'fraca' }
                } else { if ($num -ge 970) { return 'media' } else { return 'fraca' } }
            }
            if ($n -match 'TITAN|A\d{3,4}\b|RTX\s*A\d') { return 'forte' }
        }
        'AMD' {
            if ($n -match '\bRX\s*(\d{3,4})') {
                $num = [int]$Matches[1]
                if ($num -ge 9000) { if (($num % 100) -ge 70) { return 'forte' } else { return 'media' } }
                if ($num -ge 1000) {
                    $h = [int][math]::Floor($num / 100) % 10
                    if ($h -ge 7) { return 'forte' } elseif ($h -eq 6) { return 'media' } else { return 'fraca' }
                } else { if ($num -ge 570) { return 'media' } else { return 'fraca' } }
            }
            if ($n -match 'Vega\s*(56|64)|Radeon\s*VII') { return 'media' }
        }
        'Intel' {
            if ($n -match 'Arc.*?([AB])(\d{3})') {
                $num = [int]$Matches[2]
                if ($num -ge 770) { return 'forte' } elseif ($num -ge 570) { return 'media' } else { return 'fraca' }
            }
        }
    }
    return $null
}

function Get-VramTier([double]$gb) {
    if ($gb -le 4.5) { return '<=4GB' }
    if ($gb -lt 11.5) { return '6-8GB' }
    return '>=12GB'
}

# normaliza GPUs (inteira x dedicada, VRAM em GB "redondo")
foreach ($g in $gpus) {
    $int = Test-IntegratedGpu $g.name $g.vendor
    if ($g.PSObject.Properties['fake_integrated'] -and $null -ne $g.fake_integrated) { $int = [bool]$g.fake_integrated }
    $g | Add-Member -NotePropertyName integrated -NotePropertyValue $int -Force
    $gb = [double]$g.vram_gb
    $near = [math]::Round($gb)
    if ($gb -gt 0 -and $near -gt 0 -and ([math]::Abs($gb - $near) / $near) -le 0.06) { $gb = $near } else { $gb = [math]::Round($gb, 1) }
    $g | Add-Member -NotePropertyName vram_gb_round -NotePropertyValue $gb -Force
    $g | Add-Member -NotePropertyName driver_friendly -NotePropertyValue (Convert-DriverVersion $g.vendor $g.driver_raw) -Force
}
if ($gpus.Count -eq 0) { Add-Warn 'Nenhuma GPU detectada; assumindo perfil minimo.' }

# GPU principal: dedicada com mais VRAM; senao a primeira
$primary = $null
if ($gpus.Count -gt 0) {
    $primary = $gpus | Sort-Object @{Expression = { -not $_.integrated }; Descending = $true }, @{Expression = { $_.vram_gb_round }; Descending = $true } | Select-Object -First 1
}
if ($gpus.Count -gt 1) { Add-Reason ("Mais de uma GPU: a principal para o jogo e '{0}' ({1}, {2} GB)." -f $primary.name, $(if ($primary.integrated) { 'integrada' } else { 'dedicada' }), $primary.vram_gb_round) }

$gpuVendor = 'desconhecido'; $gpuClass = 'desconhecida'; $vramGb = 0.0; $gpuTier = 'fraca'; $vramTier = '<=4GB'
if ($primary) {
    $gpuVendor = $primary.vendor.ToLower()
    $gpuClass = $(if ($primary.integrated) { 'integrada' } else { 'dedicada' })
    $vramGb = [double]$primary.vram_gb_round
    $t = Get-GpuTierByName $primary
    if (-not $t) { if ($vramGb -le 4.5) { $t = 'fraca' } elseif ($vramGb -lt 11.5) { $t = 'media' } else { $t = 'forte' }; Add-Reason "GPU '$($primary.name)': modelo nao reconhecido, tier pela VRAM." }
    $gpuTier = $t
    $vramTier = Get-VramTier $vramGb
    if ($primary.integrated) { $vramTier = '<=4GB' }
}

$cores = [int]$cpu.cores; $mhz = [int]$cpu.mhz
if ($cores -le 4 -or $mhz -lt 2500) { $cpuTier = 'fraca' }
elseif ($cores -le 6 -or $mhz -lt 3300) { $cpuTier = 'media' }
else { $cpuTier = 'forte' }
$cpuLowClock = ($mhz -gt 0 -and $mhz -lt 2800)
$cpuGen = Get-CpuGeneration $cpu

$Prof = [ordered]@{
    cpu_tier = $cpuTier; gpu_tier = $gpuTier; vram_tier = $vramTier
    vendor = $gpuVendor; cpu_vendor = $cpu.vendor.ToLower(); gpu_class = $gpuClass
}

# ---------------------------------------------------------------- Recomendacao
# preset
$presetWhy = ''
if ($gpuClass -eq 'integrada' -or $gpuTier -eq 'fraca' -or $vramTier -eq '<=4GB') {
    $preset = 'performance'; $presetWhy = 'GPU integrada/fraca ou VRAM <= 4 GB: o jogo precisa de resolucao e memoria minimas.'
} elseif ($cores -le 6 -or $cpuLowClock) {
    $preset = 'performance'
    $presetWhy = "CPU com $cores nucleos fisicos / $mhz MHz (<= 6 nucleos ou clock baixo): o jogo e limitado pela CPU, entao preset performance (os reducores de CPU de risco experimental ficam como estao: o detector nunca os liga)."
} elseif ($cpuTier -eq 'forte' -and $gpuTier -eq 'forte' -and $vramTier -eq '>=12GB') {
    $preset = 'quality'; $presetWhy = 'CPU forte, GPU forte e VRAM >= 12 GB: da para subir a qualidade.'
} else {
    $preset = 'balanced'; $presetWhy = 'Hardware intermediario: preset aprovado (balanced).'
}
$presetKey = @{ performance = 'low'; balanced = 'medium'; quality = 'high' }[$preset]   # options*.json presets use the ids low/medium/high (round 8)
Add-Reason "Preset '$preset': $presetWhy"

$Opts = [ordered]@{}     # id -> valor
$Suggestions = New-Object System.Collections.ArrayList   # opcoes de risco: so sugeridas em texto, nunca ligadas
$script:RiskSkipped = @{}
$RiskyLevels = @('experimental', 'needs-test', 'high')
# Valores de "hardware" em options-extra.json: any | lowvram | highcpu | multi-gpu | amd-x3d (+ amd/nvidia/intel, etc.)
$script:HwFlags = @{
    lowvram  = ($primary -and $vramGb -le 6)                                  # VRAM <= 6 GB (8 GB ou mais NAO conta)
    highcpu  = (($cores -ge 8 -or [int]$cpu.threads -ge 16) -and -not $cpuLowClock)
    multigpu = ($gpus.Count -gt 1)                                            # mais de uma GPU (iGPU + dGPU conta)
    amdx3d   = ($cpu.vendor -eq 'AMD' -and $cpu.name -match 'X3D')
}
function Test-ExtraHw($hw) {
    # True se a opcao (campo "hardware") se aplica a esta maquina.
    if ($null -eq $hw -or "$hw" -eq '') { return $true }
    $vendor = $gpuVendor; $cls = $gpuClass
    $tokens = @()
    $minV = $null; $maxV = $null
    if ($hw -is [string]) { $tokens = @("$hw" -split '[,|;/\s]+' | Where-Object { $_ }) }
    elseif ($hw -is [System.Array]) { foreach ($x in $hw) { $tokens += @("$x" -split '[,|;/\s]+' | Where-Object { $_ }) } }
    else {
        foreach ($k in 'vendor', 'vendors', 'gpu', 'cpu', 'gpu_class', 'class') {
            $v = Get-FakeProp $hw $k
            if ($null -ne $v) { foreach ($x in @($v)) { $tokens += $(if ($k -eq 'cpu') { "cpu-$x" } else { "$x" }) } }
        }
        $minV = Get-FakeProp $hw 'min_vram_gb'; $maxV = Get-FakeProp $hw 'max_vram_gb'
    }
    $tokens = @($tokens | ForEach-Object { $_.ToLower() })
    $ok = $true
    if ($tokens.Count -gt 0 -and -not ($tokens -contains 'any' -or $tokens -contains 'all' -or $tokens -contains 'todos')) {
        $ok = $false
        foreach ($t in $tokens) {
            switch -Regex ($t) {
                '^(nvidia|amd|intel)$'              { if ($t -eq $vendor) { $ok = $true } }
                '^cpu[-_:]?(amd|intel)$'            { if ($Matches[1] -eq $Prof.cpu_vendor) { $ok = $true } }
                '^(dedicada|dedicated|discrete)$'   { if ($cls -eq 'dedicada') { $ok = $true } }
                '^(integrada|integrated|igpu)$'     { if ($cls -eq 'integrada') { $ok = $true } }
                '^(forte|strong|fraca|weak|media|medium)$' { }
                '^lowvram$'                         { if ($script:HwFlags.lowvram) { $ok = $true } }
                '^highcpu$'                         { if ($script:HwFlags.highcpu) { $ok = $true } }
                '^multi[-_]?gpu$'                   { if ($script:HwFlags.multigpu) { $ok = $true } }
                '^amd[-_]?x3d$'                     { if ($script:HwFlags.amdx3d) { $ok = $true } }
            }
        }
    }
    if ($ok -and $null -ne $minV -and $vramGb -lt [double]$minV) { $ok = $false }
    if ($ok -and $null -ne $maxV -and $vramGb -gt [double]$maxV) { $ok = $false }
    return $ok
}

function Set-Opt([string]$id, $value, [string]$why) {
    if (-not $ById.ContainsKey($id)) { Add-Warn "Opcao '$id' nao existe no catalogo; ignorada."; return }
    $o = $ById[$id]
    if ($o.kind -eq 'special' -or -not $o.name) { return }
    $ex = $ExtraById[$id]
    $hw = $null
    if ($ex) { $hw = Get-FakeProp $ex 'hardware' }
    if ($null -eq $hw) { $hw = Get-FakeProp $o 'hardware' }
    if (-not (Test-ExtraHw $hw)) { return }
    $risk = "$(Get-FakeProp $o 'risk')".ToLower()
    if ($RiskyLevels -contains $risk) { $script:RiskSkipped[$id] = $true; return }   # nunca ligadas pelo detector
    $v = "$value"
    switch ($o.kind) {
        'choice' { if (@($o.values | ForEach-Object { "$($_.value)" }) -notcontains $v) { Add-Warn "Valor '$v' invalido para $id; ignorado."; return } }
        'toggle' { if ($v -notin @('0', '1')) { Add-Warn "Valor '$v' invalido para $id; ignorado."; return } }
        'number' {
            $d = 0.0; [void][double]::TryParse($v, [Globalization.NumberStyles]::Float, [Globalization.CultureInfo]::InvariantCulture, [ref]$d)
            if ($null -ne $o.min -and $d -lt [double]$o.min) { $d = [double]$o.min }
            if ($null -ne $o.max -and $d -gt [double]$o.max) { $d = [double]$o.max }
            $v = $d.ToString('0.###', [Globalization.CultureInfo]::InvariantCulture)
        }
    }
    $old = $null; if ($Opts.Contains($id)) { $old = $Opts[$id] }
    $Opts[$id] = $v
    if ($why -and $old -ne $v) { Add-Reason ("{0} ({1}) = '{2}': {3}" -f $o.name, $id, $v, $why) }
}

# 1) base: valores do preset escolhido, para opcoes de graficos/desempenho/correcoes (nao mexe em mouse, console, log, painel)
$skipGroups = @('interface', 'controls', 'advanced')
foreach ($o in $Catalog.options) {
    if ($o.kind -eq 'special' -or -not $o.name) { continue }
    if ($o.group -in $skipGroups -or $o.tab -in @('controls', 'advanced')) { continue }
    $pp = Get-FakeProp $o 'presets'
    if ($null -eq $pp) { continue }
    $pv = Get-FakeProp $pp $presetKey
    if ($null -eq $pv) { continue }
    Set-Opt $o.id $pv ''
}
Add-Reason "Base: valores do preset '$preset' do catalogo (opcoes de graficos, desempenho e correcoes; mouse/console/log nao sao tocados)."
# opcoes extras (outro agente): so as marcadas com hardware que se aplicam, ou com presets
foreach ($ex in $ExtraOpts) {
    if (-not $ex.id -or -not $ex.name) { continue }
    $exHw = Get-FakeProp $ex 'hardware'
    $exRisk = "$(Get-FakeProp $ex 'risk')".ToLower()
    if (($RiskyLevels -contains $exRisk) -and $exHw -and ("$exHw" -notmatch '(^|[^a-z])any([^a-z]|$)') -and (Test-ExtraHw $exHw)) {
        $lbl = "$(Get-FakeProp $ex 'label')"; if (-not $lbl) { $lbl = $ex.id }
        [void]$Suggestions.Add(("{0} ({1}, risco {2}): combina com este PC [{3}]. Fica desligada; teste so se quiser, uma por vez, em Diagnostics & advanced." -f $lbl, $ex.name, $exRisk, ($exHw -join ',')))
        $script:RiskSkipped[$ex.id] = $true
        continue
    }
    $pp = Get-FakeProp $ex 'presets'
    $pv = $null
    if ($pp) { $pv = Get-FakeProp $pp $presetKey }
    if ($null -eq $pv) { $pv = Get-FakeProp $ex 'recommended' }
    if ($null -eq $pv -and (Get-FakeProp $ex 'hardware')) { $pv = Get-FakeProp $ex 'default' }
    if ($null -ne $pv -and "$pv" -ne '') { Set-Opt $ex.id $pv ("opcao extra marcada para este hardware ({0})." -f ((Get-FakeProp $ex 'hardware') | ConvertTo-Json -Compress)) }
}

# 2) VRAM -> escala e texturas
switch ($vramTier) {
    '<=4GB' {
        Set-Opt 'render_scale' '0.5' 'VRAM <= 4 GB (ou GPU integrada): escala minima.'
        Set-Opt 'texture_room' '70' 'VRAM <= 4 GB: texturas moderadas, deixa folga para nao vazar para a RAM.'
        Set-Opt 'card_room_targets' '1280' 'VRAM <= 4 GB: reserva menor para render targets (escala 0.5 usa menos).'
        Set-Opt 'card_buffers_mb' '512' 'VRAM <= 4 GB: pool de buffers pequeno.'
    }
    '6-8GB' {
        if ([double]$Opts['render_scale'] -gt 0.667) { Set-Opt 'render_scale' '0.667' 'VRAM <= 8 GB: escala conservadora (maximo 0.667; 1.0 nunca e usado no perfil Series S).' }
        $tr = $(if ($vramGb -le 6.5) { '80' } else { '85' })
        Set-Opt 'texture_room' $tr "VRAM de $vramGb GB: texturas moderadas, deixa folga de VRAM."
        if ($vramGb -le 6.5) { Set-Opt 'card_buffers_mb' '1024' 'VRAM de 6 GB: pool de buffers menor.' }
        if ("$($Opts['display_mode'])" -ne '1280x720') { Set-Opt 'display_mode' '1280x720' 'VRAM <= 8 GB: modo reportado 720p.' }
    }
    '>=12GB' {
        if ($preset -eq 'quality') { Set-Opt 'card_buffers_mb' '2048' 'VRAM >= 12 GB: pool de buffers maior.' }
        Add-Reason 'VRAM >= 12 GB: texturas e escala do preset mantidas (escala nunca chega a 1.0).'
    }
}
# trava: nunca 1.0 no Series S
if ($Opts.Contains('render_scale') -and [double]::Parse($Opts['render_scale'], [Globalization.CultureInfo]::InvariantCulture) -ge 1.0) {
    Set-Opt 'render_scale' '0.667' 'regra: ESCALA 1.0 e proibida no perfil Series S.'
}
if ($Opts.Contains('console_profile') -and $Opts['console_profile'] -ne 'series-s') { Set-Opt 'console_profile' 'series-s' 'perfil Series S (o Series X roda a 3-5 FPS).' }

# 3) tela
if ($screen.height -gt 0 -and $screen.height -lt 1080) {
    Set-Opt 'window_size' '1280x720' ("Tela {0}x{1} menor que 1080p: janela 1280x720." -f $screen.width, $screen.height)
    Set-Opt 'display_mode' '1280x720' ("Tela {0}x{1} menor que 1080p: modo 720p." -f $screen.width, $screen.height)
}

# 4) CPU
$logic = [int]$cpu.threads
if ($cores -le 4) {
    Set-Opt 'thin_threads' '2' "CPU com $cores nucleos: menos threads de trabalho."
    Set-Opt 'under_threads' '2' "CPU com $cores nucleos."
    Set-Opt 'view_threads' '2' "CPU com $cores nucleos."
    Set-Opt 'pipeline_workers' '2' "CPU com $cores nucleos: poucos workers de shader."
} elseif ($cores -ge 8 -and -not $cpuLowClock) {
    Set-Opt 'thin_threads' '6' "CPU com $cores nucleos: mais threads aproveitam os nucleos extras."
    Set-Opt 'under_threads' '4' "CPU com $cores nucleos."
    Set-Opt 'view_threads' '4' "CPU com $cores nucleos."
    Set-Opt 'pipeline_workers' '4' "CPU com $cores nucleos."
} else {
    Add-Reason "Threads: $cores nucleos fisicos = faixa que o catalogo ja aprova (4/3/3/3); mantidos."
}
if ($cores -le 6 -or $cpuLowClock) {
    Add-Reason 'CPU fraca/media: reducores de CPU (VICTORY_SEND_CHANGED, MWAITX_SLEEP, LEAN_RECORD, IA_DEDUP, ENTRY_MEMO, TARGET_MEMO, ROOT_BIND_CACHE, CARD_WINDOWS_MB) existem no preset performance, mas o detector nao os liga (risco experimental); ligue-os voce mesmo no launcher, um por vez.'
}

# 5) RAM / disco
if ($ram -gt 0 -and $ram -lt 16) {
    Set-Opt 'warm_up_max' '10' "RAM de $ram GB (< 16): aquecimento de shaders mais curto."
    Set-Opt 'card_buffers_mb' '1024' "RAM de $ram GB: pool de buffers menor."
    Add-Warn "RAM de $ram GB e pouca; o recomendado sao 16 GB ou mais."
}
if ($ram -gt 0 -and $ram -lt 12) { Add-Warn 'Com menos de 12 GB de RAM o jogo provavelmente vai travar/paginar.' }
if ($disk.type -eq 'HDD') { Add-Warn 'O jogo esta em HDD: carregamento lento e travadas de streaming. Mova a pasta para um SSD.' }
if ($disk.fs -and $disk.fs -ne 'NTFS' -and $disk.fs -ne 'Desconhecido') { Add-Warn ("Sistema de arquivos '{0}' (nao NTFS): o mod de icones PC usa hardlinks e exige NTFS; mantenha USAR_ICONES_PC=0." -f $disk.fs) }
if (-not $py.installed) { Add-Warn 'Python 3 nao encontrado: os botoes do PC (mouse_stick.py) nao vao funcionar ate instalar o Python 3.' }
if ($gpuClass -eq 'integrada') { Add-Warn 'Apenas GPU integrada detectada: o jogo provavelmente nao roda bem. Use o preset performance e espere FPS baixo.' }
if ($gpuVendor -ne 'nvidia' -and $gpuVendor -ne 'desconhecido') {
    Add-Reason ("Fabricante {0}: opcoes marcadas apenas para NVIDIA sao ignoradas; opcoes marcadas '{0}' em options-extra.json sao aplicadas (se o arquivo existir)." -f $gpuVendor.ToUpper())
}
if (-not (Test-Path -LiteralPath $ExtraPath)) { Add-Reason 'launcher\options-extra.json nao existe (ainda): nenhuma opcao especifica de fabricante foi aplicada.' }

if ($script:RiskSkipped.Count -gt 0) { Add-Reason ("{0} opcoes com risco experimental/needs-test/high nunca sao ligadas pelo detector (mantidas como estao); so sao sugeridas em texto quando combinam com o hardware." -f $script:RiskSkipped.Count) }

# 6) dicionario NOME -> valor (vazio = sem linha, como no contrato)
$EnvMap = [ordered]@{}
foreach ($id in $Opts.Keys) {
    $o = $ById[$id]
    if ($o.name -and "$($Opts[$id])" -ne '') { $EnvMap["$($o.name)"] = "$($Opts[$id])" }
}

$Result = [ordered]@{
    detected = [ordered]@{
        cpu = [ordered]@{ name = $cpu.name; vendor = $cpu.vendor; physical_cores = $cores; logical_cores = $logic; max_mhz = $mhz; generation = $cpuGen }
        ram_gb = $ram
        gpus = @($gpus | ForEach-Object { [ordered]@{ name = $_.name; vendor = $_.vendor; vram_gb = $_.vram_gb_round; vram_source = $_.vram_source
                    class = $(if ($_.integrated) { 'integrada' } else { 'dedicada' }); driver = $_.driver_friendly; driver_raw = $_.driver_raw; primary = ($_ -eq $primary) } })
        game_disk = $disk
        python = $py
        screen = $screen
    }
    profile = $Prof
    recommendation = [ordered]@{ preset = $preset; options = $Opts; env = $EnvMap }
    suggestions = @($Suggestions)
    warnings = @($Warnings)
    explain = @($Reasons)
}

# ---------------------------------------------------------------- Saidas
function ConvertTo-AsciiJson($obj) {
    $s = $obj | ConvertTo-Json -Depth 8
    $sb = New-Object System.Text.StringBuilder
    foreach ($ch in $s.ToCharArray()) { if ([int]$ch -gt 126) { [void]$sb.AppendFormat('\u{0:x4}', [int]$ch) } else { [void]$sb.Append($ch) } }
    return $sb.ToString()
}

if ($WriteEnv) {
    $lines = New-Object System.Collections.ArrayList
    [void]$lines.Add('@echo off')
    foreach ($k in $EnvMap.Keys) { [void]$lines.Add(('set "{0}={1}"' -f $k, $EnvMap[$k])) }
    $text = ($lines -join "`r`n") + "`r`n"
    $dir = Split-Path -Parent $WriteEnv
    if ($dir -and -not (Test-Path -LiteralPath $dir)) { throw "Pasta de destino nao existe: $dir" }
    [IO.File]::WriteAllText($WriteEnv, $text, [Text.Encoding]::ASCII)
}

if ($Json) {
    ConvertTo-AsciiJson $Result
    return
}

# resumo legivel
$d = $Result.detected
$line = ('=' * 64)
Write-Output $line
Write-Output ' DETECTOR DE HARDWARE (somente leitura)'
if ($FakeObj) { Write-Output ' *** SIMULADO com -Fake: valores abaixo nao sao desta maquina ***' }
Write-Output $line
Write-Output ("CPU      : {0}" -f $d.cpu.name)
Write-Output ("           {0} | {1} nucleos fisicos / {2} logicos | {3:N2} GHz | {4}" -f $d.cpu.vendor, $d.cpu.physical_cores, $d.cpu.logical_cores, ($d.cpu.max_mhz / 1000), $d.cpu.generation)
Write-Output ("RAM      : {0} GB" -f $d.ram_gb)
foreach ($g in $d.gpus) {
    $mark = $(if ($g.primary) { ' (principal)' } else { '' })
    Write-Output ("GPU      : {0}{1}" -f $g.name, $mark)
    Write-Output ("           {0} | {1} | VRAM {2} GB [{3}] | driver {4}" -f $g.vendor, $g.class, $g.vram_gb, $g.vram_source, $g.driver)
}
Write-Output ("Disco    : {0} em {1} | {2} | {3}{4}" -f $d.game_disk.drive, $d.game_disk.model, $d.game_disk.type, $d.game_disk.fs, $(if ($d.game_disk.bus) { " | " + $d.game_disk.bus } else { '' }))
Write-Output ("Python 3 : {0}" -f $(if ($d.python.installed) { "instalado ($($d.python.version))" } else { 'NAO encontrado' }))
Write-Output ("Tela     : {0}x{1} @ {2} Hz" -f $d.screen.width, $d.screen.height, $d.screen.refresh_hz)
Write-Output ''
Write-Output ("Perfil   : cpu_tier={0}  gpu_tier={1}  vram_tier={2}  vendor={3}  ({4})" -f $Prof.cpu_tier, $Prof.gpu_tier, $Prof.vram_tier, $Prof.vendor, $Prof.gpu_class)
Write-Output ("RECOMENDACAO: preset = {0}" -f $preset.ToUpper())
Write-Output 'Variaveis de ambiente:'
foreach ($k in $EnvMap.Keys) { Write-Output ("  {0}={1}" -f $k, $EnvMap[$k]) }
if ($Warnings.Count -gt 0) {
    Write-Output ''
    Write-Output 'Avisos:'
    foreach ($w in $Warnings) { Write-Output ("  ! {0}" -f $w) }
}
if ($Suggestions.Count -gt 0) {
    Write-Output ''
    Write-Output 'Sugestoes (nada foi ligado):'
    foreach ($w in $Suggestions) { Write-Output ("  ? {0}" -f $w) }
}
if ($Explain) {
    Write-Output ''
    Write-Output 'Por que:'
    foreach ($r in $Reasons) { Write-Output ("  - {0}" -f $r) }
}
if ($WriteEnv) { Write-Output ''; Write-Output ("Arquivo gravado: {0} ({1} variaveis)" -f $WriteEnv, $EnvMap.Count) }
