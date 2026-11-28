<#
  Freakshow - GTA VI launcher (start screen)
  PowerShell 5.1 + WinForms. Run with -STA.
  Usage:
    Freak-Launcher.ps1                          open the window (exit 0 = PLAY, 2 = cancelled/closed)
    Freak-Launcher.ps1 -Headless -Preset balanced   write state + env files without a window
    Freak-Launcher.ps1 -Check                   validate options.json (+ options-extra.json) (exit 1 on problems)
    Freak-Launcher.ps1 -Headless -Detect        run tools\Detect-Hardware.ps1 and apply its preset + variables (no window)
    -Root <path>       override the freakshow folder (default: parent of this script's folder)
    -OptionsFile <p>   override the options.json path (testing)
    -ExtraFile <p>     override the options-extra.json path (default: options-extra.json next to the options file, if it exists)
  Env: FREAK_INPUT_INI overrides the input.ini path (default %LOCALAPPDATA%\VIctory\input.ini)

  The window shows GROUPS (see launcher\CONTRACT.md): each group has a master selector
  (Off / Default / Max FPS / Max quality ...) and a collapsible "Details" with every option of the group.
  The "All options" tab lists every option (with variable names) and a search box.
#>
param(
    [switch]$Headless,
    [string]$Preset = '',
    [switch]$Check,
    [switch]$Detect,
    [string]$Root = '',
    [string]$OptionsFile = '',
    [string]$ExtraFile = ''
)

$ErrorActionPreference = 'Stop'
$script:SW = [System.Diagnostics.Stopwatch]::StartNew()
$Inv = [System.Globalization.CultureInfo]::InvariantCulture
[System.Threading.Thread]::CurrentThread.CurrentCulture = $Inv
[System.Threading.Thread]::CurrentThread.CurrentUICulture = $Inv

$AppTitle = 'Freakshow - GTA VI launcher'
if (-not $Root) { $Root = Split-Path -Parent $PSScriptRoot }
$Root = [System.IO.Path]::GetFullPath($Root)
$ConfigDir = Join-Path $Root 'config'
$StatePath = Join-Path $ConfigDir 'launcher-state.ini'
$EnvPath = Join-Path $ConfigDir 'launcher-env.cmd'
$SimPath = Join-Path (Join-Path $Root 'tools') 'Simulador-Mouse-3D.html'
if (-not $OptionsFile) {
    $OptionsFile = Join-Path $PSScriptRoot 'options.json'
    if (-not (Test-Path -LiteralPath $OptionsFile)) {
        $sample = Join-Path (Join-Path $PSScriptRoot 'launcher-dev') 'options.sample.json'
        if (Test-Path -LiteralPath $sample) { $OptionsFile = $sample }
    }
}
if (-not $ExtraFile) { $ExtraFile = Join-Path (Split-Path -Parent $OptionsFile) 'options-extra.json' }
if ($env:FREAK_INPUT_INI) { $InputIni = $env:FREAK_INPUT_INI }
else { $InputIni = Join-Path (Join-Path $env:LOCALAPPDATA 'VIctory') 'input.ini' }

$KnownKinds = @('choice', 'toggle', 'number', 'special')
$KnownEffects = @('fps', 'quality', 'input', 'stability', 'cpu', 'memory')
$KnownRisks = @('safe', 'experimental', 'needs-test')
$KnownModes = @('off', 'default', 'fps', 'quality')
$modeText = @{ off = 'Off'; default = 'Default'; fps = 'Max FPS'; quality = 'Max quality' }

# ---------------------------------------------------------------- helpers
function Prop($o, $n, $d = $null) {
    if ($null -eq $o) { return $d }
    $p = $o.PSObject.Properties[$n]
    if ($p -and $null -ne $p.Value) { return $p.Value }
    return $d
}
function ToS($x) {
    if ($null -eq $x) { return '' }
    if ($x -is [bool]) { if ($x) { return '1' } else { return '0' } }
    return [string]::Format($Inv, '{0}', $x)
}
function Fmt([double]$d, [int]$dec) { return [string]::Format([System.Globalization.CultureInfo]::InvariantCulture, '{0:F' + $dec + '}', $d) }
function ParseD([string]$s, [double]$fallback) {
    $r = 0.0
    if ([double]::TryParse($s, [System.Globalization.NumberStyles]::Float, $Inv, [ref]$r)) { return $r }
    return $fallback
}
function ValEq($a, $b) {
    $x = ToS $a; $y = ToS $b
    if ($x -eq $y) { return $true }
    if ($x -eq '' -or $y -eq '') { return $false }
    $p = 0.0; $q = 0.0
    if ([double]::TryParse($x, [System.Globalization.NumberStyles]::Float, $Inv, [ref]$p) -and [double]::TryParse($y, [System.Globalization.NumberStyles]::Float, $Inv, [ref]$q)) { return ($p -eq $q) }
    return $false
}
function IsOn($v) {
    if ($null -eq $v) { return $false }
    $s = ([string]$v).Trim().ToLowerInvariant()
    return -not ($s -eq '' -or $s -eq '0' -or $s -eq 'false' -or $s -eq 'off' -or $s -eq 'no' -or $s -eq 'xbox')
}
function NormPrompts($v) {
    $s = ([string]$v).Trim().ToLowerInvariant()
    if ($s -eq 'pc' -or $s -eq '1') { return 'pc' }
    return 'xbox'
}
function Clean-Ascii([string]$s) {
    if ($null -eq $s) { return '' }
    $sb = New-Object System.Text.StringBuilder
    foreach ($c in $s.ToCharArray()) {
        $n = [int]$c
        if ($n -ge 32 -and $n -le 126 -and $c -ne '"') { [void]$sb.Append($c) }
    }
    return $sb.ToString().Trim()
}
function Write-AsciiFile([string]$path, [string[]]$lines) {
    $dir = Split-Path -Parent $path
    if ($dir -and -not (Test-Path -LiteralPath $dir)) { [void](New-Item -ItemType Directory -Force -Path $dir) }
    $text = ($lines -join "`r`n") + "`r`n"
    [System.IO.File]::WriteAllText($path, $text, [System.Text.Encoding]::ASCII)
}

# ---------------------------------------------------------------- options model
function Test-Val($o, [string]$v) {
    if ($v -eq '') { return $true }
    switch ($o.kind) {
        'number' {
            $r = 0.0
            if (-not [double]::TryParse($v, [System.Globalization.NumberStyles]::Float, $Inv, [ref]$r)) { return $false }
            return ($r -ge $o.min -and $r -le $o.max)
        }
        'special' { return $true }
        default {
            foreach ($x in $o.values) { if ($x.value -eq $v) { return $true } }
            return $false
        }
    }
}

function Read-Json([string]$path, $problems, [string]$tag) {
    try { return (Get-Content -LiteralPath $path -Raw -Encoding UTF8 | ConvertFrom-Json) }
    catch { [void]$problems.Add("[$tag] JSON parse error: " + $_.Exception.Message); return $null }
}

function Load-Model([string]$path, [string]$extraPath) {
    $problems = New-Object System.Collections.ArrayList
    $model = @{ presets = @(); tabs = @(); groups = @(); options = @(); extraCount = 0 }
    if (-not (Test-Path -LiteralPath $path)) {
        [void]$problems.Add("options file not found: $path")
        return @{ Model = $model; Problems = $problems }
    }
    $raw = Read-Json $path $problems 'options.json'
    if ($null -eq $raw) { return @{ Model = $model; Problems = $problems } }
    $srcs = @(@{ raw = $raw; src = 'options.json' })
    if ($extraPath -and ((Split-Path -Leaf $extraPath) -ne (Split-Path -Leaf $path)) -and (Test-Path -LiteralPath $extraPath)) {
        $xr = Read-Json $extraPath $problems 'options-extra.json'
        if ($null -ne $xr) { $srcs += , @{ raw = $xr; src = 'options-extra.json' } }
    }
    $loopPath = Join-Path (Split-Path -Parent $path) 'options-loop.json'
    if ((Split-Path -Leaf $path) -eq 'options.json' -and (Test-Path -LiteralPath $loopPath)) {
        $lr = Read-Json $loopPath $problems 'options-loop.json'
        if ($null -ne $lr) { $srcs += , @{ raw = $lr; src = 'options-extra.json' } }
    }
    foreach ($p in @(Prop $raw 'presets' @())) {
        $model.presets += , @{ id = (ToS (Prop $p 'id' '')); label = (ToS (Prop $p 'label' '')); help = (ToS (Prop $p 'help' '')) }
    }
    $tabSeen = @{}
    foreach ($s in $srcs) {
        foreach ($t in @(Prop $s.raw 'tabs' @())) {
            $tid = ToS (Prop $t 'id' '')
            if ($tid -ne '' -and -not $tabSeen.ContainsKey($tid)) {
                $tabSeen[$tid] = $true
                $model.tabs += , @{ id = $tid; label = (ToS (Prop $t 'label' '')) }
            }
        }
    }
    if ($model.presets.Count -eq 0) { [void]$problems.Add('no presets defined') }
    $presetIds = @($model.presets | ForEach-Object { $_.id })
    $tabIds = @($model.tabs | ForEach-Object { $_.id })

    # ---- groups
    $groupSeen = @{}
    foreach ($s in $srcs) {
        foreach ($g in @(Prop $s.raw 'groups' @())) {
            $gid = ToS (Prop $g 'id' '')
            if ($gid -eq '') { [void]$problems.Add("[$($s.src)] a group has no id"); continue }
            if ($groupSeen.ContainsKey($gid)) { [void]$problems.Add("[$($s.src)] duplicate group id: $gid"); continue }
            $groupSeen[$gid] = $true
            $gm = @{ id = $gid; label = (ToS (Prop $g 'label' $gid)); help = (ToS (Prop $g 'help' '')); modes = @(); modeLabels = @{}
                off = (ToS (Prop $g 'off' 'all')).ToLowerInvariant(); inline = [bool](Prop $g 'inline' $false); opts = @(); all = @(); src = $s.src }
            foreach ($m in @(Prop $g 'modes' @())) {
                $ms = (ToS $m).ToLowerInvariant()
                if ($KnownModes -notcontains $ms) { [void]$problems.Add("[group $gid] unknown mode '$ms' (known: $($KnownModes -join ', '))") }
                elseif ($gm.modes -notcontains $ms) { $gm.modes += $ms }
            }
            if (-not $gm.inline -and $gm.modes.Count -eq 0) { $gm.modes = @('default') }
            $ml = Prop $g 'mode_labels' $null
            if ($ml) { foreach ($pp in $ml.PSObject.Properties) { $gm.modeLabels[$pp.Name] = ToS $pp.Value } }
            if ($gm.off -ne 'all' -and $gm.off -ne 'experimental') { [void]$problems.Add("[group $gid] unknown off policy '$($gm.off)' (all | experimental)") }
            $model.groups += , $gm
        }
    }
    if (-not $groupSeen.ContainsKey('advanced')) {
        $model.groups += , @{ id = 'advanced'; label = 'Diagnostics & advanced'; help = 'Options without a group.'; modes = @('default'); modeLabels = @{}
            off = 'all'; inline = $false; opts = @(); all = @(); src = 'builtin' }
        $groupSeen['advanced'] = $true
    }

    # ---- options
    $seen = @{}
    foreach ($s in $srcs) {
        foreach ($r in @(Prop $s.raw 'options' @())) {
            $id = ToS (Prop $r 'id' '')
            $tabGiven = (ToS (Prop $r 'tab' '')) -ne ''
            $grp = ToS (Prop $r 'group' '')
            if ($grp -eq '') { if ($id -eq 'prompts' -and $groupSeen.ContainsKey('interface')) { $grp = 'interface' } else { $grp = 'advanced' } }
            $o = @{
                id = $id; tab = (ToS (Prop $r 'tab' 'advanced')); group = $grp; label = (ToS (Prop $r 'label' $id)); help = (ToS (Prop $r 'help' ''))
                kind = (ToS (Prop $r 'kind' 'choice')).ToLowerInvariant(); name = (ToS (Prop $r 'name' ''))
                default = (ToS (Prop $r 'default' '')); values = @(); min = 0.0; max = 0.0; step = 1.0
                presets = @{}; modes = @{}; effect = (ToS (Prop $r 'effect' '')).ToLowerInvariant(); risk = (ToS (Prop $r 'risk' 'safe')).ToLowerInvariant()
                level = (ToS (Prop $r 'level' 'basic')).ToLowerInvariant(); requires = (ToS (Prop $r 'requires' ''))
                shader = [bool](Prop $r 'shader_cache' $false); input_ini = (ToS (Prop $r 'input_ini' '')); src = $s.src
            }
            if ($id -eq '') { [void]$problems.Add("[$($s.src)] an option has no id"); continue }
            if ($seen.ContainsKey($id)) { [void]$problems.Add("[$($s.src)] duplicate option id: $id"); continue }
            $seen[$id] = $true
            if ($KnownKinds -notcontains $o.kind) { [void]$problems.Add("[$id] unknown kind '$($o.kind)'") }
            if ($tabGiven -and $tabIds -notcontains $o.tab) { [void]$problems.Add("[$id] unknown tab '$($o.tab)'") }
            if (-not $groupSeen.ContainsKey($o.group)) { [void]$problems.Add("[$id] unknown group '$($o.group)'") }
            if ($o.effect -ne '' -and $KnownEffects -notcontains $o.effect) { [void]$problems.Add("[$id] unknown effect '$($o.effect)'") }
            if ($KnownRisks -notcontains $o.risk) { [void]$problems.Add("[$id] unknown risk '$($o.risk)'") }
            foreach ($v in @(Prop $r 'values' @())) {
                $o.values += , @{ value = (ToS (Prop $v 'value' '')); label = (ToS (Prop $v 'label' (Prop $v 'value' ''))) }
            }
            if ($o.kind -eq 'toggle' -and $o.values.Count -eq 0) {
                $o.values = @(@{ value = '0'; label = 'Off' }, @{ value = '1'; label = 'On'; })
                $o.plainToggle = $true
            }
            if ($o.kind -eq 'number') {
                $o.min = ParseD (ToS (Prop $r 'min' 0)) 0
                $o.max = ParseD (ToS (Prop $r 'max' 0)) 0
                $o.step = ParseD (ToS (Prop $r 'step' 1)) 1
                if ($o.step -le 0) { $o.step = 1 }
                if ($o.max -lt $o.min) { [void]$problems.Add("[$id] number max < min") }
            }
            if ($o.kind -eq 'choice' -and $o.values.Count -eq 0) { [void]$problems.Add("[$id] choice without values") }
            $pr = Prop $r 'presets' $null
            if ($pr) { foreach ($pp in $pr.PSObject.Properties) { $o.presets[$pp.Name] = ToS $pp.Value } }
            $mo = Prop $r 'modes' $null
            if ($mo) { foreach ($pp in $mo.PSObject.Properties) { $o.modes[$pp.Name.ToLowerInvariant()] = ToS $pp.Value } }
            if ($o.kind -ne 'special' -and $o.name -eq '') { [void]$problems.Add("[$id] empty name") }
            if ($o.id -eq 'prompts') { $o.kind = 'special'; $o.default = NormPrompts $o.default }
            if ($o.level -ne 'basic' -and $o.level -ne 'advanced') { [void]$problems.Add("[$id] unknown level '$($o.level)'") }
            if ($s.src -ne 'options.json') { $model.extraCount++ }
            $model.options += , $o
        }
    }
    # second pass: cross checks
    foreach ($o in $model.options) {
        $id = $o.id
        if ($o.requires -ne '' -and -not $seen.ContainsKey($o.requires)) { [void]$problems.Add("[$id] requires unknown option '$($o.requires)'") }
        if ($o.kind -ne 'special') {
            if (-not (Test-Val $o $o.default)) { [void]$problems.Add("[$id] default '$($o.default)' is not a valid value") }
        }
        foreach ($k in $o.presets.Keys) {
            if ($presetIds -notcontains $k) { [void]$problems.Add("[$id] preset '$k' is not defined in presets") }
            elseif ($o.kind -ne 'special' -and -not (Test-Val $o $o.presets[$k])) { [void]$problems.Add("[$id] preset '$k' value '$($o.presets[$k])' is not valid") }
        }
        foreach ($k in $o.modes.Keys) {
            if ($KnownModes -notcontains $k) { [void]$problems.Add("[$id] unknown mode '$k' in modes (known: $($KnownModes -join ', '))") }
            elseif ($o.kind -ne 'special' -and -not (Test-Val $o $o.modes[$k])) { [void]$problems.Add("[$id] mode '$k' value '$($o.modes[$k])' is not valid") }
        }
        # an option that defines SOME preset values must define all of them (none at all = follows its default)
        if ($o.level -ne 'advanced' -and $o.kind -ne 'special' -and $o.presets.Count -gt 0) {
            foreach ($presetId in $presetIds) {
                if (-not $o.presets.ContainsKey($presetId)) { [void]$problems.Add("[$id] missing value for preset '$presetId'") }
            }
        }
    }
    if (-not ($model.options | Where-Object { $_.id -eq 'prompts' })) {
        $pg = 'advanced'; if ($groupSeen.ContainsKey('interface')) { $pg = 'interface' }
        $model.options += , @{ id = 'prompts'; tab = 'controls'; group = $pg; label = 'On-screen buttons'; help = ''; kind = 'special'; name = 'USAR_ICONES_PC'
            default = 'xbox'; values = @(); min = 0.0; max = 0.0; step = 1.0; presets = @{}; modes = @{}; effect = 'input'; risk = 'safe'; level = 'basic'
            requires = ''; shader = $false; input_ini = ''; src = 'builtin' }
    }
    return @{ Model = $model; Problems = $problems }
}

# ---- groups: membership, master values
$script:GroupById = @{}
function Build-GroupOpts($model) {
    $by = @{}
    foreach ($g in $model.groups) { $g.opts = @(); $g.all = @(); $by[$g.id] = $g }
    foreach ($o in $model.options) {
        if ($o.id -eq 'mouse_config') { continue }
        $g = $by[$o.group]
        if (-not $g) { $g = $by['advanced'] }
        $g.all += , $o
        if ($o.kind -ne 'special' -and $o.id -ne 'prompts' -and $o.id -ne 'hide_console' -and -not $g.inline) { $g.opts += , $o }
    }
    $script:GroupById = $by
}
function Test-InlineOpt($o) {
    if ($o.id -eq 'prompts' -or $o.id -eq 'hide_console') { return $true }
    $g = $script:GroupById[$o.group]
    return ($g -and $g.inline)
}
function Test-PresetOpt($o) {
    return ($o.level -ne 'advanced' -and $o.kind -ne 'special' -and $o.id -ne 'mouse_config' -and -not (Test-InlineOpt $o))
}
function Get-DefVal($o) {
    if ($o.presets.ContainsKey('balanced')) { return $o.presets['balanced'] }
    return $o.default
}
function Get-PresetVal($o, [string]$presetId) {
    if ($o.presets.ContainsKey($presetId)) { return $o.presets[$presetId] }
    return (Get-DefVal $o)
}
function Get-OffVal($o) {
    if ($o.default -eq '') { return '' }
    if ($o.kind -eq 'number') { return (Get-DefVal $o) }
    foreach ($x in $o.values) { if ($x.value -eq '0') { return '0' } }
    return ''
}
function Get-ModeValue($o, $g, [string]$mode) {
    if ($o.modes.ContainsKey($mode)) { return $o.modes[$mode] }
    switch ($mode) {
        'default' { return (Get-DefVal $o) }
        'fps' { return (Get-PresetVal $o 'performance') }
        'quality' { return (Get-PresetVal $o 'quality') }
        'off' {
            if ($g.off -eq 'experimental' -and $o.risk -eq 'safe') { return (Get-DefVal $o) }
            return (Get-OffVal $o)
        }
    }
    return (Get-DefVal $o)
}
$script:ModeCache = @{}
function Get-GroupModeMap($g, [string]$mode) {
    $key = $g.id + '|' + $mode
    if (-not $script:ModeCache.ContainsKey($key)) {
        $map = @{}
        foreach ($o in $g.opts) { $map[$o.id] = [string](Get-ModeValue $o $g $mode) }
        $script:ModeCache[$key] = $map
    }
    return $script:ModeCache[$key]
}

# ---------------------------------------------------------------- state / env / input.ini
$script:Vals = @{}
$script:CurPreset = 'balanced'
$script:ShowOnStart = '1'
$script:Mouse = @{ Enabled = '1'; Sens = 0.81; Boost = 1.6; Dead = 0.017; InvertY = '0'; Toggle = 'F4' }
# what the emulator (gameinput.rs) assumes for a key missing from input.ini
$MouseCodeDefaults = @{ Enabled = '1'; Sens = 1.0; Boost = 1.0; Dead = 0.05; InvertY = '0'; Toggle = 'F4' }

function Reset-Defaults($model) {
    foreach ($o in $model.options) {
        if ($o.id -eq 'mouse_config') { continue }
        $script:Vals[$o.id] = $o.default
    }
    if ($script:Vals.ContainsKey('prompts')) { $script:Vals['prompts'] = NormPrompts $script:Vals['prompts'] }
}
function Apply-Preset($model, [string]$presetId) {
    foreach ($o in $model.options) {
        if (Test-PresetOpt $o) { $script:Vals[$o.id] = Get-PresetVal $o $presetId }
    }
    $script:CurPreset = $presetId
}
function Test-PresetMatch($model, [string]$presetId) {
    foreach ($o in $model.options) {
        if ((Test-PresetOpt $o) -and -not (ValEq $script:Vals[$o.id] (Get-PresetVal $o $presetId))) { return $false }
    }
    return $true
}
function Load-State($model) {
    if (-not (Test-Path -LiteralPath $StatePath)) { return }
    $byId = @{}
    foreach ($o in $model.options) { $byId[$o.id] = $o }
    foreach ($line in [System.IO.File]::ReadAllLines($StatePath)) {
        $i = $line.IndexOf('=')
        if ($i -lt 1) { continue }
        $k = $line.Substring(0, $i).Trim()
        $v = $line.Substring($i + 1).Trim()
        if ($k -eq 'show_on_start') { if ($v -eq '0') { $script:ShowOnStart = '0' } else { $script:ShowOnStart = '1' } }
        elseif ($k -eq 'preset') { $script:CurPreset = $v }
        elseif ($k.StartsWith('opt.')) {
            $id = $k.Substring(4)
            if ($byId.ContainsKey($id)) {
                $o = $byId[$id]
                if ($id -eq 'prompts') { $script:Vals[$id] = NormPrompts $v }
                elseif ($o.kind -ne 'special' -and (Test-Val $o $v)) { $script:Vals[$id] = $v }
            }
        }
    }
}
function Save-State($model) {
    $lines = @("show_on_start=$($script:ShowOnStart)", "preset=$($script:CurPreset)")
    foreach ($o in $model.options) {
        if ($o.id -eq 'mouse_config') { continue }
        $lines += ('opt.' + $o.id + '=' + (Clean-Ascii ([string]$script:Vals[$o.id])))
    }
    Write-AsciiFile $StatePath $lines
}
function Save-Env($model) {
    $lines = @('@echo off')
    $byId = @{}
    foreach ($o in $model.options) { $byId[$o.id] = $o }
    foreach ($o in $model.options) {
        if ($o.id -eq 'mouse_config') { continue }
        if ($o.kind -eq 'special' -and $o.id -ne 'prompts') { continue }
        if ($o.requires -ne '' -and $byId.ContainsKey($o.requires) -and -not (IsOn $script:Vals[$o.requires])) { continue }
        $name = Clean-Ascii $o.name
        if ($o.id -eq 'prompts') {
            if ($name -eq '') { $name = 'USAR_ICONES_PC' }
            if ((NormPrompts $script:Vals['prompts']) -eq 'pc') { $val = '1' } else { $val = '0' }
        }
        else { $val = Clean-Ascii ([string]$script:Vals[$o.id]) }
        if ($name -eq '' -or $val -eq '') { continue }
        $val = $val.Replace('%', '%%')
        $lines += ('set "' + $name + '=' + $val + '"')
    }
    Write-AsciiFile $EnvPath $lines
}
function Load-Mouse {
    if (-not (Test-Path -LiteralPath $InputIni)) { return }
    foreach ($k in @($MouseCodeDefaults.Keys)) { $script:Mouse[$k] = $MouseCodeDefaults[$k] }   # a key missing from the file = the emulator's own default
    foreach ($line in [System.IO.File]::ReadAllLines($InputIni)) {
        if ($line -match '^\s*MouseToggle\s*=\s*([^#;]*)') { $tg = $Matches[1].Trim(); if ($tg -ne '') { $script:Mouse.Toggle = $tg }; continue }
        if ($line -match '^\s*(Mouse\w+)\s*=\s*(\S+)') {
            $v = $Matches[2]
            switch ($Matches[1]) {
                'MouseEnabled' { $script:Mouse.Enabled = $(if (IsOn $v) { '1' } else { '0' }) }
                'MouseInvertY' { $script:Mouse.InvertY = $(if (IsOn $v) { '1' } else { '0' }) }
                'MouseSensitivity' { $script:Mouse.Sens = ParseD $v 0.81 }
                'MouseCameraBoost' { $script:Mouse.Boost = ParseD $v 1.6 }
                'MouseDeadzone' { $script:Mouse.Dead = ParseD $v 0.017 }
            }
        }
    }
}
function Save-InputIni {
    $dir = Split-Path -Parent $InputIni
    if (-not (Test-Path -LiteralPath $dir)) { [void](New-Item -ItemType Directory -Force -Path $dir) }
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    if (Test-Path -LiteralPath $InputIni) { $lines = [System.IO.File]::ReadAllLines($InputIni) }
    else {
        $def = Join-Path $ConfigDir 'input.default.ini'
        if (Test-Path -LiteralPath $def) { $lines = [System.IO.File]::ReadAllLines($def) } else { $lines = @() }
    }
    $new = [ordered]@{
        MouseEnabled     = $script:Mouse.Enabled
        MouseSensitivity = (Fmt $script:Mouse.Sens 3)
        MouseCameraBoost = (Fmt $script:Mouse.Boost 3)
        MouseDeadzone    = (Fmt $script:Mouse.Dead 3)
        MouseInvertY     = $script:Mouse.InvertY
        MouseToggle      = $script:Mouse.Toggle
    }
    $done = @{}
    $out = New-Object System.Collections.ArrayList
    foreach ($line in $lines) {
        $hit = $false
        foreach ($k in $new.Keys) {
            if ($line -match ('^\s*' + $k + '\s*=')) {
                if (-not $done.ContainsKey($k)) { [void]$out.Add("$k = $($new[$k])"); $done[$k] = $true }
                $hit = $true; break
            }
        }
        if (-not $hit) { [void]$out.Add($line) }
    }
    foreach ($k in $new.Keys) { if (-not $done.ContainsKey($k)) { [void]$out.Add("$k = $($new[$k])") } }
    [System.IO.File]::WriteAllText($InputIni, (($out -join "`r`n") + "`r`n"), $utf8)
}

# ---------------------------------------------------------------- load + CLI modes
$loaded = Load-Model $OptionsFile $ExtraFile
$Model = $loaded.Model
# options mirrored to input.ini (mouse) are handled by the mouse window, never by env/rows
$Model.options = @($Model.options | Where-Object { $_.input_ini -eq '' })
Build-GroupOpts $Model
$Problems = $loaded.Problems

if ($Check) {
    if ($Problems.Count -eq 0) {
        $gtxt = @($Model.groups | ForEach-Object { '{0}={1}' -f $_.id, $_.all.Count }) -join ' '
        Write-Output ("OK: {0} options ({1} from options-extra.json), {2} groups, {3} presets ({4})" -f $Model.options.Count, $Model.extraCount, $Model.groups.Count, $Model.presets.Count, $OptionsFile)
        Write-Output ("groups: " + $gtxt)
        exit 0
    }
    foreach ($p in $Problems) { Write-Output ("PROBLEM: " + $p) }
    Write-Output ("{0} problem(s) in {1}" -f $Problems.Count, $OptionsFile)
    exit 1
}

if ($Problems.Count -gt 0) {
    $msg = "options.json has problems:`r`n`r`n" + (($Problems | Select-Object -First 15) -join "`r`n")
    if ($Headless) { Write-Output $msg; exit 2 }
    Add-Type -AssemblyName System.Windows.Forms
    [void][System.Windows.Forms.MessageBox]::Show($msg, $AppTitle, 'OK', 'Error')
    exit 2
}

Reset-Defaults $Model
Apply-Preset $Model 'balanced'
Load-State $Model

# ---------------------------------------------------------------- hardware detector (tools\Detect-Hardware.ps1, read-only)
function Get-DetectorPath {
    if ($env:FREAK_DETECT_SCRIPT) { return $env:FREAK_DETECT_SCRIPT }   # dev hook (tests)
    return (Join-Path (Join-Path $Root 'tools') 'Detect-Hardware.ps1')
}
# Runs the detector in a child process with -Json. $pump = keep the window alive (DoEvents) while it works.
# Returns @{ ok; hw; error }.
function Invoke-Detector([bool]$pump) {
    $script = Get-DetectorPath
    if (-not (Test-Path -LiteralPath $script -PathType Leaf)) { return @{ ok = $false; hw = $null; error = ('Detector not found: ' + $script) } }
    $ps = Join-Path $env:windir 'System32\WindowsPowerShell\v1.0\powershell.exe'
    if (-not (Test-Path -LiteralPath $ps)) { $ps = 'powershell.exe' }
    $argl = '-NoProfile -ExecutionPolicy Bypass -File "' + $script + '" -Json'
    if ($env:FREAK_DETECT_FAKE) { $argl += ' -Fake "' + $env:FREAK_DETECT_FAKE + '"' }   # dev hook: simulated hardware (JSON file)
    if ($ExtraFile -and (Test-Path -LiteralPath $ExtraFile)) { $argl += ' -ExtraFile "' + $ExtraFile + '"' }
    try {
        $psi = New-Object System.Diagnostics.ProcessStartInfo($ps, $argl)
        $psi.UseShellExecute = $false; $psi.CreateNoWindow = $true
        $psi.RedirectStandardOutput = $true; $psi.RedirectStandardError = $true
        $proc = [System.Diagnostics.Process]::Start($psi)
        $outT = $proc.StandardOutput.ReadToEndAsync(); $errT = $proc.StandardError.ReadToEndAsync()
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        while (-not $proc.WaitForExit(60)) {
            if ($pump) { [System.Windows.Forms.Application]::DoEvents() }
            if ($sw.Elapsed.TotalSeconds -gt 90) { try { $proc.Kill() } catch { }; return @{ ok = $false; hw = $null; error = 'The detector took too long (90 s) and was stopped.' } }
        }
        $proc.WaitForExit()
        $txt = $outT.Result; $etxt = $errT.Result
        $a = $txt.IndexOf('{'); $b = $txt.LastIndexOf('}')
        if ($a -lt 0 -or $b -le $a) {
            $m = ('The detector returned no data (exit code ' + $proc.ExitCode + ').')
            if ($etxt.Trim() -ne '') { $m += "`r`n" + $etxt.Trim() }
            return @{ ok = $false; hw = $null; error = $m }
        }
        $hw = $txt.Substring($a, $b - $a + 1) | ConvertFrom-Json
        return @{ ok = $true; hw = $hw; error = '' }
    } catch { return @{ ok = $false; hw = $null; error = ('Could not run the detector: ' + $_.Exception.Message) } }
}
# Settings the detector may change: plain options only. Never inline items (Xbox/PC buttons, console, mouse, Skip frames),
# never PULAR_PASSES / HIDE_CONSOLE / USAR_ICONES_PC, and never experimental / needs-test options.
function Get-DetectPlan($hw) {
    $plan = @()
    $rec = Prop $hw 'recommendation' $null
    $opts = Prop $rec 'options' $null
    if (-not $opts) { return $plan }
    $byId = @{}
    foreach ($o in $Model.options) { $byId[$o.id] = $o }
    foreach ($pp in $opts.PSObject.Properties) {
        if (-not $byId.ContainsKey($pp.Name)) { continue }
        $o = $byId[$pp.Name]
        if ($o.kind -eq 'special' -or $o.risk -ne 'safe' -or (Test-InlineOpt $o)) { continue }
        if (@('PULAR_PASSES', 'HIDE_CONSOLE', 'USAR_ICONES_PC') -contains $o.name) { continue }
        $v = ToS $pp.Value
        if (-not (Test-Val $o $v)) { continue }
        $plan += , @{ id = $o.id; value = $v }
    }
    return $plan
}
# Preset first, then the detector's values on top. Experimental / needs-test options keep what they had.
function Apply-Detected($hw) {
    $rec = Prop $hw 'recommendation' $null
    $presetId = ToS (Prop $rec 'preset' '')
    $keep = @{}
    foreach ($o in $Model.options) { if ($o.kind -ne 'special' -and $o.risk -ne 'safe') { $keep[$o.id] = $script:Vals[$o.id] } }
    if (@($Model.presets | Where-Object { $_.id -eq $presetId }).Count -gt 0) { Apply-Preset $Model $presetId }
    foreach ($k in $keep.Keys) { $script:Vals[$k] = $keep[$k] }
    $n = 0
    foreach ($it in (Get-DetectPlan $hw)) { $script:Vals[$it.id] = $it.value; $n++ }
    $script:GroupSel = @{}
    return $n
}
function Get-PresetLabel([string]$presetId) {
    foreach ($p in $Model.presets) { if ($p.id -eq $presetId) { return $p.label } }
    return $presetId
}
function Get-DetectText($hw, $plan) {
    $nl = "`r`n"
    $d = Prop $hw 'detected' $null
    $cpu = Prop $d 'cpu' $null
    $t = 'YOUR PC' + $nl
    $ghz = (ParseD (ToS (Prop $cpu 'max_mhz' 0)) 0) / 1000.0
    $t += ('  CPU   ' + (ToS (Prop $cpu 'name' '?')) + ' - ' + (ToS (Prop $cpu 'physical_cores' '?')) + ' cores / ' + (ToS (Prop $cpu 'logical_cores' '?')) + ' threads, ' + (Fmt $ghz 2) + ' GHz') + $nl
    foreach ($g in @(Prop $d 'gpus' @())) {
        $cls = 'dedicated'; if ((ToS (Prop $g 'class' '')) -eq 'integrada') { $cls = 'integrated' }
        $mark = ''; if (Prop $g 'primary' $false) { $mark = '  (main)' }
        $t += ('  GPU   ' + (ToS (Prop $g 'name' '?')) + ' - ' + $cls + ', VRAM ' + (ToS (Prop $g 'vram_gb' '?')) + ' GB' + $mark) + $nl
    }
    $t += ('  RAM   ' + (ToS (Prop $d 'ram_gb' '?')) + ' GB') + $nl
    $dk = Prop $d 'game_disk' $null
    $dtxt = (ToS (Prop $dk 'drive' '?')) + ' ' + (ToS (Prop $dk 'type' '?')) + ', ' + (ToS (Prop $dk 'fs' '?'))
    $dmodel = ToS (Prop $dk 'model' ''); if ($dmodel -ne '') { $dtxt += ' (' + $dmodel + ')' }
    $t += ('  Disk  ' + $dtxt + '  - the drive of the game folder') + $nl + $nl
    $rec = Prop $hw 'recommendation' $null
    $pid2 = ToS (Prop $rec 'preset' '')
    $t += 'RECOMMENDED' + $nl
    $t += ('  Preset: ' + (Get-PresetLabel $pid2) + ' (' + $pid2 + ')') + $nl
    $t += ('  Plus ' + @($plan).Count + ' safe settings adjusted for this PC (resolution, texture budget, threads, shader warm-up...)') + $nl
    $t += '  Not touched: Xbox/PC buttons, console window, mouse aiming, Skip frames (stays Off),' + $nl
    $t += '  and every experimental / needs-test option.' + $nl
    $w = @(Prop $hw 'warnings' @())
    if ($w.Count -gt 0) { $t += $nl + 'WARNINGS' + $nl; foreach ($x in $w) { $t += '  ! ' + (ToS $x) + $nl } }
    $sg = @(Prop $hw 'suggestions' @())
    if ($sg.Count -gt 0) { $t += $nl + 'SUGGESTIONS (nothing is switched on; try them yourself, one at a time)' + $nl; foreach ($x in $sg) { $t += '  ? ' + (ToS $x) + $nl } }
    $ex = @(Prop $hw 'explain' @())
    if ($ex.Count -gt 0) { $t += $nl + 'WHY' + $nl; foreach ($x in $ex) { $t += '  - ' + (ToS $x) + $nl } }
    return $t
}

if ($Headless) {
    if ($Preset) {
        $ids = @($Model.presets | ForEach-Object { $_.id })
        if ($ids -notcontains $Preset) { Write-Output "Unknown preset '$Preset' (known: $($ids -join ', '))"; exit 2 }
        Apply-Preset $Model $Preset
    }
    if ($Detect) {
        $dr = Invoke-Detector $false
        if (-not $dr.ok) { Write-Output ('Detect failed: ' + $dr.error); exit 3 }
        $dn = Apply-Detected $dr.hw
        Write-Output ('Detected: preset=' + $script:CurPreset + ', ' + $dn + ' settings applied')
    }
    Save-State $Model
    Save-Env $Model
    Write-Output "Wrote $StatePath and $EnvPath"
    exit 0
}

# ---------------------------------------------------------------- GUI
Add-Type -TypeDefinition @'
using System.Runtime.InteropServices;
public static class FreakNative { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }
'@ -ErrorAction SilentlyContinue
try { [void][FreakNative]::SetProcessDPIAware() } catch { }
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Application]::EnableVisualStyles()
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System;
using System.Drawing;
using System.Windows.Forms;
public static class Backdrop {
    public static Bitmap Cache; public static Form Host; public static Bitmap Src;
    public static void Rebuild(Size sz) {
        if (Src == null || sz.Width < 8 || sz.Height < 8) { Cache = null; return; }
        Bitmap b = new Bitmap(sz.Width, sz.Height);
        using (Graphics g = Graphics.FromImage(b)) {
            g.InterpolationMode = System.Drawing.Drawing2D.InterpolationMode.HighQualityBicubic;
            double k = Math.Max((double)sz.Width / Src.Width, (double)sz.Height / Src.Height);
            int w = (int)Math.Ceiling(Src.Width * k), h = (int)Math.Ceiling(Src.Height * k);
            g.DrawImage(Src, (sz.Width - w) / 2, (sz.Height - h) / 2, w, h);
            using (SolidBrush br = new SolidBrush(Color.FromArgb(92, 255, 255, 255))) g.FillRectangle(br, 0, 0, sz.Width, sz.Height);
        }
        Bitmap old = Cache; Cache = b; if (old != null) old.Dispose();
    }
    public static void Paint(Control c, Graphics g, int alpha, Color tint) {
        Rectangle r = c.ClientRectangle;
        if (Cache != null && Host != null && Host.IsHandleCreated) {
            Point o = Host.PointToClient(c.PointToScreen(Point.Empty));
            g.DrawImage(Cache, r, o.X, o.Y, r.Width, r.Height, GraphicsUnit.Pixel);
        } else { using (SolidBrush b0 = new SolidBrush(c.BackColor)) g.FillRectangle(b0, r); }
        if (alpha > 0) using (SolidBrush b = new SolidBrush(Color.FromArgb(alpha, tint))) g.FillRectangle(b, r);
    }
}
public class FreakPanel : Panel {
    public int Alpha = 0; public Color Tint = Color.FromArgb(8, 14, 34);
    public FreakPanel() { SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true); }
    protected override void OnPaintBackground(PaintEventArgs e) { Backdrop.Paint(this, e.Graphics, Alpha, Tint); }
}
public class FreakFlow : FlowLayoutPanel {
    public int Alpha = 0; public Color Tint = Color.FromArgb(8, 14, 34);
    public FreakFlow() { SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true); }
    protected override void OnPaintBackground(PaintEventArgs e) { Backdrop.Paint(this, e.Graphics, Alpha, Tint); }
    protected override void OnScroll(ScrollEventArgs se) { base.OnScroll(se); Invalidate(true); }
    protected override void OnMouseWheel(MouseEventArgs me) { base.OnMouseWheel(me); Invalidate(true); }
}
public class InfoButton : Control {
    public bool Hot; public Color Accent = Color.FromArgb(61, 139, 255);
    public InfoButton() {
        SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.SupportsTransparentBackColor | ControlStyles.Selectable | ControlStyles.StandardClick, true);
        Size = new Size(18, 18); TabStop = true; Cursor = Cursors.Hand; BackColor = Color.Transparent;
    }
    protected override void OnMouseEnter(EventArgs e) { Hot = true; Invalidate(); base.OnMouseEnter(e); }
    protected override void OnMouseLeave(EventArgs e) { Hot = false; Invalidate(); base.OnMouseLeave(e); }
    protected override void OnGotFocus(EventArgs e) { Invalidate(); base.OnGotFocus(e); }
    protected override void OnLostFocus(EventArgs e) { Invalidate(); base.OnLostFocus(e); }
    protected override bool IsInputKey(Keys k) { return k == Keys.Enter || k == Keys.Space || base.IsInputKey(k); }
    protected override void OnKeyDown(KeyEventArgs e) { if (e.KeyCode == Keys.Space || e.KeyCode == Keys.Enter) { OnClick(EventArgs.Empty); e.Handled = true; } base.OnKeyDown(e); }
    protected override void OnPaint(PaintEventArgs e) {
        Graphics g = e.Graphics;
        g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias; g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.AntiAliasGridFit;
        Rectangle r = new Rectangle(1, 1, Width - 3, Height - 3);
        Color fill = Hot ? Color.FromArgb(135, 185, 255) : Accent;
        using (SolidBrush b = new SolidBrush(fill)) g.FillEllipse(b, r);
        if (Focused) using (Pen p = new Pen(Color.White, 1.6f)) g.DrawEllipse(p, r);
        using (Font f = new Font("Segoe UI", 8.5f, FontStyle.Bold)) using (StringFormat sf = new StringFormat()) {
            sf.Alignment = StringAlignment.Center; sf.LineAlignment = StringAlignment.Center;
            using (SolidBrush tb = new SolidBrush(Hot ? Color.FromArgb(12, 24, 56) : Color.White))
                g.DrawString("i", f, tb, new RectangleF(0, 0, Width, Height + 1), sf);
        }
    }
}
'@
Load-Mouse

function C($hex) { return [System.Drawing.ColorTranslator]::FromHtml($hex) }
$cBg = C '#1b1d23'; $cPanel = C '#23262e'; $cCard = C '#2b2f3a'; $cText = C '#eceff4'; $cGrey = C '#d2d8e4'
$cSel = C '#34445f'; $cAccent = C '#3d8bff'; $cTag = C '#9ccaff'; $cAmber = C '#f5b13d'; $cGreen = C '#2ea44f'; $cLine = C '#3a3f4c'
$fUi = New-Object System.Drawing.Font('Segoe UI', 9.5)
$fSmall = New-Object System.Drawing.Font('Segoe UI', 8.5)
$fBold = New-Object System.Drawing.Font('Segoe UI Semibold', 10)
$fTitle = New-Object System.Drawing.Font('Segoe UI Semibold', 17)
$fBig = New-Object System.Drawing.Font('Segoe UI Semibold', 14)
$arrDown = [string][char]0x25BE
$arrUp = [string][char]0x25B4

$script:Busy = $false
$script:Ready = $false
$script:ExitCode = 2
$script:Setters = @{}
$script:RowRight = @{}
$script:AdvRows = New-Object System.Collections.ArrayList
$script:Rows = New-Object System.Collections.ArrayList
$script:GroupUi = @{}
$script:GroupSel = @{}
$tips = New-Object System.Windows.Forms.ToolTip
$tips.AutoPopDelay = 30000; $tips.InitialDelay = 200; $tips.ReshowDelay = 100
$tips.OwnerDraw = $true
$fTip = New-Object System.Drawing.Font('Segoe UI', 9.5)
$tipFlags = [System.Windows.Forms.TextFormatFlags]::WordBreak -bor [System.Windows.Forms.TextFormatFlags]::NoPrefix -bor [System.Windows.Forms.TextFormatFlags]::Left -bor [System.Windows.Forms.TextFormatFlags]::Top
function Measure-Tip([string]$t) {
    $sz = [System.Windows.Forms.TextRenderer]::MeasureText($t, $fTip, (New-Object System.Drawing.Size(420, 0)), $tipFlags)
    return (New-Object System.Drawing.Size(($sz.Width + 22), ($sz.Height + 18)))
}
$tips.add_Popup({ param($s, $e) $e.ToolTipSize = Measure-Tip ($s.GetToolTip($e.AssociatedControl)) })
$tips.add_Draw({
    param($s, $e)
    $b = $e.Bounds
    $br = New-Object System.Drawing.SolidBrush((C '#1e222c')); $e.Graphics.FillRectangle($br, $b); $br.Dispose()
    $pen = New-Object System.Drawing.Pen($cAccent, 1); $e.Graphics.DrawRectangle($pen, 0, 0, ($b.Width - 1), ($b.Height - 1)); $pen.Dispose()
    [System.Windows.Forms.TextRenderer]::DrawText($e.Graphics, $e.ToolTipText, $fTip, (New-Object System.Drawing.Rectangle(11, 9, ($b.Width - 22), ($b.Height - 18))), $cText, $tipFlags)
})
# show the tooltip of an info button (click / keyboard focus), kept inside the screen
function Show-Tip($ctl) {
    $text = $tips.GetToolTip($ctl)
    if ($text -eq '') { return }
    $sz = Measure-Tip $text
    $wa = [System.Windows.Forms.Screen]::FromControl($ctl).WorkingArea
    $p = $ctl.PointToScreen((New-Object System.Drawing.Point(0, ($ctl.Height + 4))))
    $x = $p.X; $y = $p.Y
    if (($x + $sz.Width) -gt ($wa.Right - 4)) { $x = $wa.Right - 4 - $sz.Width }
    if ($x -lt $wa.Left) { $x = $wa.Left }
    if (($y + $sz.Height) -gt ($wa.Bottom - 4)) { $y = $ctl.PointToScreen((New-Object System.Drawing.Point(0, 0))).Y - $sz.Height - 4 }
    $pt = $ctl.PointToClient((New-Object System.Drawing.Point($x, $y)))
    $tips.Show($text, $ctl, $pt.X, $pt.Y, 30000)
}
function New-Info([string]$text) {
    $b = New-Object InfoButton
    $tips.SetToolTip($b, $text)
    $b.add_Click({ param($s, $e) Show-Tip $s })
    $b.add_GotFocus({ param($s, $e) Show-Tip $s })
    $b.add_LostFocus({ param($s, $e) $tips.Hide($s) })
    return $b
}
function New-RoundPath([double]$x, [double]$y, [double]$w, [double]$h, [double]$r) {
    $gp = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $gp.AddArc($x, $y, $d, $d, 180, 90); $gp.AddArc(($x + $w - $d), $y, $d, $d, 270, 90)
    $gp.AddArc(($x + $w - $d), ($y + $h - $d), $d, $d, 0, 90); $gp.AddArc($x, ($y + $h - $d), $d, $d, 90, 90)
    $gp.CloseFigure()
    return $gp
}

function New-Glass([int]$alpha) {
    $p = New-Object FreakPanel
    $p.Alpha = $alpha; $p.BackColor = $cBg
    return $p
}
function New-Label($text, $font, $color) {
    $l = New-Object System.Windows.Forms.Label
    $l.Text = $text; $l.UseMnemonic = $false; $l.Font = $font; $l.ForeColor = $color; $l.AutoSize = $true; $l.BackColor = [System.Drawing.Color]::Transparent
    return $l
}
function Style-Button($b, $bg, $fg) {
    $b.FlatStyle = 'Flat'; $b.BackColor = $bg; $b.ForeColor = $fg; $b.FlatAppearance.BorderColor = $cLine
    $b.FlatAppearance.BorderSize = 1; $b.UseVisualStyleBackColor = $false; $b.Cursor = 'Hand'; $b.Font = $fUi
}

$form = New-Object System.Windows.Forms.Form
$form.Text = $AppTitle
$form.AutoScaleDimensions = New-Object System.Drawing.SizeF(96, 96)
$form.AutoScaleMode = 'Dpi'
$form.ClientSize = New-Object System.Drawing.Size(980, 720)
$form.MinimumSize = New-Object System.Drawing.Size(820, 560)
$form.StartPosition = 'CenterScreen'
$form.BackColor = $cBg; $form.ForeColor = $cText; $form.Font = $fUi

# ----- state helpers
$lblMode = New-Label '' $fBold (C '#a9d0ff')
$presetButtons = @{}
function Refresh-PresetUi {
    $txt = 'Custom'
    foreach ($p in $Model.presets) {
        $b = $presetButtons[$p.id]
        if ($p.id -eq $script:CurPreset) { $b.BackColor = $cAccent; $b.ForeColor = [System.Drawing.Color]::White; $txt = 'Preset: ' + $p.label }
        else { $b.BackColor = $cCard; $b.ForeColor = $cText }
    }
    $lblMode.Text = $txt
}
# after a manual change: keep the current preset only if the values still match it, else pick a matching one, else Custom
function Sync-Preset {
    if (-not $script:Ready) { return }
    $found = 'custom'
    if ($script:CurPreset -ne 'custom' -and (Test-PresetMatch $Model $script:CurPreset)) { $found = $script:CurPreset }
    else { foreach ($p in $Model.presets) { if (Test-PresetMatch $Model $p.id) { $found = $p.id; break } } }
    if ($script:CurPreset -ne $found) { $script:CurPreset = $found; Refresh-PresetUi }
}
function Get-GroupMatch($g) {
    $cands = @()
    foreach ($m in $g.modes) {
        $map = Get-GroupModeMap $g $m
        $ok = $true
        foreach ($o in $g.opts) { if (-not (ValEq $script:Vals[$o.id] $map[$o.id])) { $ok = $false; break } }
        if ($ok) { $cands += $m }
    }
    if ($cands.Count -eq 0) { return '' }
    if ($cands -contains 'default' -and -not ($script:GroupSel[$g.id] -and ($cands -contains $script:GroupSel[$g.id]))) { return 'default' }
    $sel = $script:GroupSel[$g.id]
    if ($sel -and ($cands -contains $sel)) { return $sel }
    return $cands[0]
}
function Refresh-Groups {
    foreach ($g in $Model.groups) {
        $ui = $script:GroupUi[$g.id]
        if (-not $ui) { continue }
        $m = Get-GroupMatch $g
        foreach ($b in $ui.btns) {
            if ($b.Tag -eq $m) { $b.BackColor = $cAccent; $b.ForeColor = [System.Drawing.Color]::White }
            else { $b.BackColor = $cCard; $b.ForeColor = $cText }
        }
        if ($m -eq '') { $ui.status.Text = '- custom (see Details)' } else { $ui.status.Text = '' }
    }
}
function Mark-Custom {
    Sync-Preset
    Refresh-Groups
}
function Update-Requires {
    foreach ($o in $Model.options) {
        if ($o.requires -ne '' -and $script:RowRight.ContainsKey($o.id)) {
            $en = IsOn $script:Vals[$o.requires]
            foreach ($p in $script:RowRight[$o.id]) { $p.Enabled = $en }
        }
    }
}
function Add-Setter($id, [scriptblock]$sb) {
    if (-not $script:Setters.ContainsKey($id)) { $script:Setters[$id] = New-Object System.Collections.ArrayList }
    [void]$script:Setters[$id].Add($sb)
}
function Set-Val($id, $v) {
    $script:Vals[$id] = $v
    $was = $script:Busy
    $script:Busy = $true
    try { if ($script:Setters.ContainsKey($id)) { foreach ($s in $script:Setters[$id]) { & $s $v } } }
    finally { $script:Busy = $was }
    Update-Requires
}
function User-Change($id, $v) {
    if ($script:Busy) { return }
    $old = [string]$script:Vals[$id]; $new = [string]$v
    if ($old -eq $new) { return }
    $a = 0.0; $b = 0.0
    if ([double]::TryParse($old, [System.Globalization.NumberStyles]::Float, $Inv, [ref]$a) -and [double]::TryParse($new, [System.Globalization.NumberStyles]::Float, $Inv, [ref]$b) -and $a -eq $b) { return }
    Set-Val $id $v; Mark-Custom
}
function Push-All {
    foreach ($o in $Model.options) { if ($o.id -ne 'mouse_config') { Set-Val $o.id $script:Vals[$o.id] } }
    Refresh-Groups
}
function Apply-GroupMode([string]$gid, [string]$mode) {
    $g = $script:GroupById[$gid]
    $map = Get-GroupModeMap $g $mode
    foreach ($o in $g.opts) { Set-Val $o.id $map[$o.id] }
    $script:GroupSel[$gid] = $mode
    Mark-Custom
}

# ----- tags
function Add-Tag($panel, $text, $color) {
    $t = New-Label $text $fSmall $color
    $t.Margin = New-Object System.Windows.Forms.Padding(6, 6, 0, 0)
    $panel.Controls.Add($t)
}
$effectText = @{ fps = 'FPS'; quality = 'Quality'; input = 'Input'; stability = 'Stability'; cpu = 'CPU'; memory = 'Memory' }

# ----- option row
function New-Row($o, [bool]$showName) {
    $id = $o.id
    $row = New-Object FreakPanel
    $row.Alpha = 192; $row.BackColor = $cPanel; $row.Height = 38; $row.Width = 900
    $row.Margin = New-Object System.Windows.Forms.Padding(0, 0, 0, 6)
    $ltxt = $o.label
    if ($o.shader) { $ltxt += '  (first start slower)' }
    $lbl = New-Label $ltxt $fBold $cText
    $row.Controls.Add($lbl)
    $helpLbl = $null; $nl = $null
    $tipText = $o.help
    if ($o.name -ne '') { $tipText += "`r`n`r`nVariable: " + $o.name }
    if ($o.risk -ne 'safe') { $tipText += "`r`nRisk: " + $o.risk }
    $info = New-Info $tipText
    $row.Controls.Add($info)
    if ($showName) {
        $gl = $o.group
        if ($script:GroupById.ContainsKey($o.group)) { $gl = $script:GroupById[$o.group].label }
        $nl = New-Label ('variable: ' + $o.name + '   (id: ' + $id + ')   group: ' + $gl) $fSmall (C '#8e98aa')
        $row.Controls.Add($nl)
    }
    $right = New-Object System.Windows.Forms.FlowLayoutPanel
    $right.FlowDirection = 'LeftToRight'; $right.WrapContents = $true; $right.AutoSize = $true; $right.BackColor = [System.Drawing.Color]::Transparent
    $row.Controls.Add($right)

    $ctl = $null
    if ($o.kind -eq 'number') {
        $nud = New-Object System.Windows.Forms.NumericUpDown
        $dec = 0
        $stepS = Fmt $o.step 6
        $stepS = $stepS.TrimEnd('0')
        if ($stepS.Contains('.')) { $dec = $stepS.Length - $stepS.IndexOf('.') - 1 }
        $nud.DecimalPlaces = $dec
        $nud.Minimum = [decimal]$o.min; $nud.Maximum = [decimal]$o.max; $nud.Increment = [decimal]$o.step
        $nud.Width = 90; $nud.BackColor = $cCard; $nud.ForeColor = $cText; $nud.BorderStyle = 'FixedSingle'
        $nud.Margin = New-Object System.Windows.Forms.Padding(0, 2, 0, 0)
        $optional = ($o.default -eq '')
        $chk = $null
        if ($optional) {
            $chk = New-Object System.Windows.Forms.CheckBox
            $chk.Text = 'set'; $chk.AutoSize = $true; $chk.ForeColor = $cGrey; $chk.BackColor = [System.Drawing.Color]::Transparent
            $chk.Margin = New-Object System.Windows.Forms.Padding(0, 4, 4, 0)
            $right.Controls.Add($chk)
        }
        $right.Controls.Add($nud)
        $getter = {
            if ($chk -and -not $chk.Checked) { return '' }
            return (Fmt ([double]$nud.Value) $dec)
        }.GetNewClosure()
        $changed = {
            if ($chk) { $nud.Enabled = $chk.Checked }
            User-Change $id (& $getter)
        }.GetNewClosure()
        $nud.add_ValueChanged($changed)
        if ($chk) { $chk.add_CheckedChanged($changed) }
        $min = $o.min; $max = $o.max
        Add-Setter $id ({
            param($v)
            if ($chk) {
                $chk.Checked = ($v -ne ''); $nud.Enabled = ($v -ne '')
            }
            if ($v -ne '') {
                $d = ParseD $v $min
                if ($d -lt $min) { $d = $min }; if ($d -gt $max) { $d = $max }
                $nud.Value = [decimal]$d
            }
        }.GetNewClosure())
        $ctl = $nud
        if ($chk) { $ctl = $chk }
    }
    elseif ($o.kind -eq 'toggle' -and $o.plainToggle) {
        $cb = New-Object System.Windows.Forms.CheckBox
        $cb.AutoSize = $true; $cb.Text = 'Off'; $cb.ForeColor = $cText; $cb.BackColor = [System.Drawing.Color]::Transparent
        $cb.Margin = New-Object System.Windows.Forms.Padding(0, 4, 0, 0)
        $right.Controls.Add($cb)
        $cb.add_CheckedChanged(({
            if ($cb.Checked) { $cb.Text = 'On' } else { $cb.Text = 'Off' }
            if ($cb.Checked) { $v = '1' } else { $v = '0' }
            User-Change $id $v
        }.GetNewClosure()))
        Add-Setter $id ({ param($v) $cb.Checked = ($v -eq '1') }.GetNewClosure())
        $ctl = $cb
    }
    else {
        $cmb = New-Object System.Windows.Forms.ComboBox
        $cmb.DropDownStyle = 'DropDownList'; $cmb.Width = 250; $cmb.BackColor = $cCard; $cmb.ForeColor = $cText; $cmb.FlatStyle = 'Flat'
        foreach ($v in $o.values) { [void]$cmb.Items.Add($v.label) }
        $vals = @($o.values | ForEach-Object { $_.value })
        $right.Controls.Add($cmb)
        $cmb.add_SelectedIndexChanged(({
            if ($cmb.SelectedIndex -ge 0) { User-Change $id $vals[$cmb.SelectedIndex] }
        }.GetNewClosure()))
        Add-Setter $id ({ param($v) $cmb.SelectedIndex = [array]::IndexOf($vals, [string]$v) }.GetNewClosure())
        $ctl = $cmb
    }
    if ($o.effect -ne '' -and $effectText.ContainsKey($o.effect)) { Add-Tag $right $effectText[$o.effect] $cTag }
    if ($o.risk -ne 'safe') { Add-Tag $right $o.risk $cAmber }
    if (-not $script:RowRight.ContainsKey($id)) { $script:RowRight[$id] = New-Object System.Collections.ArrayList }
    [void]$script:RowRight[$id].Add($right)
    $row.Tag = @{ opt = $o; help = $helpLbl; lbl = $lbl; nl = $nl; right = $right; info = $info }
    [void]$script:Rows.Add($row)
    return $row
}

function Layout-Row($row, [int]$w) {
    $t = $row.Tag
    $row.Width = $w
    $y = 8
    $t.lbl.Location = New-Object System.Drawing.Point(12, $y)
    $t.info.Location = New-Object System.Drawing.Point(($t.lbl.Right + 6), ($y + [int](($t.lbl.Height - $t.info.Height) / 2)))
    $y += $t.lbl.Height + 2
    if ($t.nl) { $t.nl.Location = New-Object System.Drawing.Point(12, $y); $y += $t.nl.Height + 2 }
    $t.right.MaximumSize = New-Object System.Drawing.Size([int]($w * 0.4 - 12), 0)
    $t.right.Location = New-Object System.Drawing.Point([int]($w * 0.6), 6)
    $bottom = [math]::Max($y + 4, $t.right.Bottom + 6)
    if ($row.Height -ne $bottom) { $row.Height = $bottom }
}

# ----- group cards (master selector + collapsible Details)
function Get-ModeLabel($g, [string]$m) {
    if ($g.modeLabels.ContainsKey($m)) { return $g.modeLabels[$m] }
    if ($g.modes.Count -eq 1 -and $m -eq 'default') { return 'Reset to default' }
    return $modeText[$m]
}
function New-GroupCard($g) {
    $card = New-Object FreakPanel
    $card.Alpha = 192; $card.BackColor = $cPanel; $card.Height = 64; $card.Width = 900
    $card.Margin = New-Object System.Windows.Forms.Padding(0, 0, 0, 6)
    $title = New-Label ($g.label + '  (' + $g.opts.Count + ')') $fBold $cText
    $status = New-Label '' $fSmall $cAmber
    $gtip = $g.help + "`r`n`r`nThe buttons on the right set all " + $g.opts.Count + " options of this group at once; Details lets you fine-tune each one."
    $ginfo = New-Info $gtip
    $card.Controls.Add($title); $card.Controls.Add($ginfo); $card.Controls.Add($status)
    $btns = New-Object System.Collections.ArrayList
    $gid = $g.id
    foreach ($m in $g.modes) {
        $b = New-Object System.Windows.Forms.Button
        $txt = Get-ModeLabel $g $m
        $b.Text = $txt; $b.Tag = $m
        $b.Size = New-Object System.Drawing.Size(([System.Windows.Forms.TextRenderer]::MeasureText($txt, $fBold).Width + 26), 30)
        Style-Button $b $cCard $cText; $b.Font = $fBold
        $mode = $m
        $b.add_Click(({ Apply-GroupMode $gid $mode }.GetNewClosure()))
        $card.Controls.Add($b); [void]$btns.Add($b)
    }
    $det = New-Object System.Windows.Forms.Button
    $det.Text = 'Details ' + $arrDown; $det.Size = New-Object System.Drawing.Size(96, 30)
    Style-Button $det $cCard $cText
    $card.Controls.Add($det)
    $detail = New-Object FreakPanel
    $detail.Alpha = 0; $detail.BackColor = $cBg; $detail.Visible = $false
    $card.Controls.Add($detail)
    $ui = @{ card = $card; g = $g; title = $title; status = $status; info = $ginfo; btns = $btns; det = $det; detail = $detail
        built = $false; open = $false; rows = (New-Object System.Collections.ArrayList) }
    $card.Tag = @{ card = $true; ui = $ui }
    $script:GroupUi[$gid] = $ui
    $det.add_Click(({ Toggle-Group $gid }.GetNewClosure()))
    return $card
}
function Layout-Card($card, [int]$w) {
    $ui = $card.Tag.ui
    $card.Width = $w
    $x = $w - 12
    $ui.det.Left = $x - $ui.det.Width; $x = $ui.det.Left - 14
    for ($i = $ui.btns.Count - 1; $i -ge 0; $i--) { $b = $ui.btns[$i]; $x -= $b.Width; $b.Left = $x; $x -= 4 }
    $ui.title.Location = New-Object System.Drawing.Point(14, 9)
    $ui.info.Location = New-Object System.Drawing.Point(($ui.title.Right + 6), (10 + [int](($ui.title.Height - $ui.info.Height) / 2)))
    $ui.status.Location = New-Object System.Drawing.Point(($ui.info.Right + 6), 12)
    $headH = [math]::Max(9 + $ui.title.Height + 9, 46)
    $by = [int](($headH - 30) / 2)
    foreach ($b in $ui.btns) { $b.Top = $by }
    $ui.det.Top = $by
    if ($ui.open) {
        $rw = $w - 24
        $y = 0
        foreach ($r in $ui.rows) { Layout-Row $r $rw; $r.Location = New-Object System.Drawing.Point(0, $y); $y += $r.Height + 4 }
        $ui.detail.SetBounds(12, $headH, $rw, $y)
        $card.Height = $headH + $y + 6
    }
    else { $card.Height = $headH }
}
function Toggle-Group([string]$gid) {
    $ui = $script:GroupUi[$gid]
    if ($ui) { Set-GroupOpen $gid (-not $ui.open) }
}
function Set-GroupOpen([string]$gid, [bool]$open) {
    $ui = $script:GroupUi[$gid]
    if (-not $ui) { return }
    if ($open -and -not $ui.built) {
        $old = $form.Cursor; $form.Cursor = [System.Windows.Forms.Cursors]::WaitCursor
        $ui.detail.SuspendLayout()
        foreach ($o in $ui.g.opts) { $r = New-Row $o $false; $ui.detail.Controls.Add($r); [void]$ui.rows.Add($r) }
        $ui.detail.ResumeLayout($false)
        $ui.built = $true
        foreach ($o in $ui.g.opts) { Set-Val $o.id $script:Vals[$o.id] }
        $form.Cursor = $old
    }
    $ui.open = $open
    $ui.detail.Visible = $open
    if ($open) { $ui.det.Text = 'Details ' + $arrUp } else { $ui.det.Text = 'Details ' + $arrDown }
    $card = $ui.card
    $par = $card.Parent
    if ($par) { $par.SuspendLayout() }
    Layout-Card $card $card.Width
    if ($par) { $par.ResumeLayout($true); if ($open) { $par.ScrollControlIntoView($card) }; $par.Invalidate($true) }
}

# ----- inline card: on-screen buttons, console, mouse
$lblMouseSummary = New-Label '' $fSmall $cGrey
function Update-MouseSummary {
    $en = 'on'; if (-not (IsOn $script:Mouse.Enabled)) { $en = 'OFF' }
    $inv = ''; if (IsOn $script:Mouse.InvertY) { $inv = ', invert Y' }
    $lblMouseSummary.Text = ('Mouse aiming: {0}; sensitivity {1}, boost {2}, deadzone {3}{4}' -f $en, (Fmt $script:Mouse.Sens 2), (Fmt $script:Mouse.Boost 3), (Fmt $script:Mouse.Dead 3), $inv)
}
# Button pictures drawn by code (no third-party icons): Xbox pad buttons / PC keyboard + mouse
function New-PromptImage([string]$kind) {
    $bmp = New-Object System.Drawing.Bitmap(244, 80)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'; $g.TextRenderingHint = 'AntiAliasGridFit'
    $sf = New-Object System.Drawing.StringFormat; $sf.Alignment = 'Center'; $sf.LineAlignment = 'Center'
    $fb = New-Object System.Drawing.Font('Segoe UI', 9, [System.Drawing.FontStyle]::Bold)
    $fs = New-Object System.Drawing.Font('Segoe UI', 8, [System.Drawing.FontStyle]::Bold)
    $white = [System.Drawing.Brushes]::White
    if ($kind -eq 'xbox') {
        $grey = New-Object System.Drawing.SolidBrush((C '#59627a'))
        foreach ($b in @(@(8, 'LB'), @(182, 'RB'))) {
            $gp = New-RoundPath $b[0] 3 54 20 9; $g.FillPath($grey, $gp); $gp.Dispose()
            $g.DrawString($b[1], $fs, $white, (New-Object System.Drawing.RectangleF($b[0], 3, 54, 20)), $sf)
        }
        $g.FillRectangle($grey, 44, 34, 14, 42); $g.FillRectangle($grey, 30, 48, 42, 14)
        $g.FillRectangle((New-Object System.Drawing.SolidBrush((C '#2b2f3a'))), 47, 51, 8, 8)
        $cx = 190; $cy = 52; $rad = 12
        foreach ($b in @(@('A', 0, 17, '#3fae49'), @('B', 17, 0, '#d9412f'), @('X', -17, 0, '#2f80d8'), @('Y', 0, -17, '#e6b422'))) {
            $br = New-Object System.Drawing.SolidBrush((C $b[3]))
            $g.FillEllipse($br, ($cx + $b[1] - $rad), ($cy + $b[2] - $rad), ($rad * 2), ($rad * 2))
            $tb = $white; if ($b[0] -eq 'Y') { $tb = [System.Drawing.Brushes]::Black }
            $g.DrawString($b[0], $fb, $tb, (New-Object System.Drawing.RectangleF(($cx + $b[1] - $rad), ($cy + $b[2] - $rad + 1), ($rad * 2), ($rad * 2))), $sf)
        }
    }
    else {
        $capB = New-Object System.Drawing.SolidBrush((C '#e4e8f1')); $capPen = New-Object System.Drawing.Pen((C '#8a94aa'), 1.2)
        $dark = New-Object System.Drawing.SolidBrush((C '#20242e'))
        foreach ($k in @(@('Tab', 6, 6, 40), @('E', 50, 6, 28), @('F', 38, 6, 0), @('Ctrl', 138, 6, 44), @('Shift', 6, 42, 60), @('Space', 72, 42, 104))) {
            if ($k[3] -eq 0) { continue }
            $x = $k[1]; $y = $k[2]; $w = $k[3]
            $gp = New-RoundPath $x $y $w 30 5; $g.FillPath($capB, $gp); $g.DrawPath($capPen, $gp); $gp.Dispose()
            $g.DrawString($k[0], $fs, $dark, (New-Object System.Drawing.RectangleF($x, $y, $w, 30)), $sf)
        }
        $gp = New-RoundPath 82 6 28 30 5; $g.FillPath($capB, $gp); $g.DrawPath($capPen, $gp); $gp.Dispose()
        $g.DrawString('F', $fs, $dark, (New-Object System.Drawing.RectangleF(82, 6, 28, 30)), $sf)
        # mouse with left / right click
        $body = New-RoundPath 196 4 36 70 17
        $g.FillPath($capB, $body)
        $g.SetClip($body)
        $g.FillRectangle((New-Object System.Drawing.SolidBrush((C '#3d8bff'))), 196, 4, 18, 32)
        $g.FillRectangle((New-Object System.Drawing.SolidBrush((C '#f5b13d'))), 214, 4, 18, 32)
        $g.ResetClip()
        $g.DrawLine($capPen, 214, 4, 214, 36); $g.DrawLine($capPen, 196, 36, 232, 36); $g.DrawPath($capPen, $body)
        $g.DrawString('L', $fs, $white, (New-Object System.Drawing.RectangleF(196, 4, 18, 32)), $sf)
        $g.DrawString('R', $fs, $dark, (New-Object System.Drawing.RectangleF(214, 4, 18, 32)), $sf)
        $body.Dispose()
    }
    $g.Dispose()
    return $bmp
}
function New-PromptCard([string]$value, [string]$title, [int]$x) {
    $c = New-Object System.Windows.Forms.Panel
    $c.Size = New-Object System.Drawing.Size(260, 118); $c.Location = New-Object System.Drawing.Point($x, 34)
    $c.BackColor = $cCard; $c.Cursor = 'Hand'
    $st = @{ sel = $false }
    $lb = New-Label $title $fBold $cText; $lb.Location = New-Object System.Drawing.Point(10, 6); $lb.Cursor = 'Hand'
    $pb = New-Object System.Windows.Forms.PictureBox
    $pb.Image = New-PromptImage $value; $pb.SizeMode = 'CenterImage'; $pb.BackColor = [System.Drawing.Color]::Transparent
    $pb.Size = New-Object System.Drawing.Size(244, 80); $pb.Location = New-Object System.Drawing.Point(8, 32); $pb.Cursor = 'Hand'
    $c.Controls.Add($lb); $c.Controls.Add($pb)
    $c.add_Paint(({
        param($s, $e)
        if ($st.sel) { $pen = New-Object System.Drawing.Pen($cAccent, 3); $e.Graphics.DrawRectangle($pen, 1, 1, ($c.Width - 3), ($c.Height - 3)) }
        else { $pen = New-Object System.Drawing.Pen($cLine, 1); $e.Graphics.DrawRectangle($pen, 0, 0, ($c.Width - 1), ($c.Height - 1)) }
        $pen.Dispose()
    }.GetNewClosure()))
    $pick = ({ Set-Val 'prompts' $value }.GetNewClosure())
    $c.add_Click($pick); $lb.add_Click($pick); $pb.add_Click($pick)
    $c.Tag = @{ st = $st }
    return $c
}
function New-InlineCard {
    $card = New-Object FreakPanel
    $card.Alpha = 192; $card.BackColor = $cPanel; $card.Height = 160; $card.Width = 900
    $card.Margin = New-Object System.Windows.Forms.Padding(0, 0, 0, 6)
    $byId = @{}; foreach ($o in $Model.options) { $byId[$o.id] = $o }
    $lblP = New-Label 'On-screen buttons' $fBold $cText; $lblP.Location = New-Object System.Drawing.Point(14, 8); $card.Controls.Add($lblP)
    $ptip = 'Choose the button prompts shown in the game: Xbox controller buttons (default) or PC keyboard and mouse icons. The PC icons need a one-time preparation done automatically at start (takes a moment, needs the game on an NTFS drive). No FPS effect.'
    if ($byId.ContainsKey('prompts') -and $byId['prompts'].help -ne '') { $ptip = $byId['prompts'].help }
    $ptip += "`r`n`r`nVariable: USAR_ICONES_PC (0 = Xbox, 1 = PC)"
    $infoP = New-Info $ptip; $infoP.Location = New-Object System.Drawing.Point(($lblP.Right + 6), 10); $card.Controls.Add($infoP)
    $cx = New-PromptCard 'xbox' 'Xbox buttons' 14
    $cp = New-PromptCard 'pc' 'PC keyboard icons' 286
    $card.Controls.Add($cx); $card.Controls.Add($cp)
    $cxs = $cx.Tag.st; $cps = $cp.Tag.st
    Add-Setter 'prompts' ({
        param($v)
        $pc = ((NormPrompts $v) -eq 'pc')
        $cxs.sel = (-not $pc); $cps.sel = $pc
        if ($pc) { $cp.BackColor = $cSel; $cx.BackColor = $cCard } else { $cx.BackColor = $cSel; $cp.BackColor = $cCard }
        $cx.Invalidate(); $cp.Invalidate()
    }.GetNewClosure())
    $chk = $null; $chkInfo = $null
    if ($byId.ContainsKey('hide_console')) {
        $chk = New-Object System.Windows.Forms.CheckBox
        $chk.Text = 'Hide console window'; $chk.AutoSize = $true; $chk.Font = $fBold; $chk.ForeColor = $cText
        $chk.BackColor = [System.Drawing.Color]::Transparent
        $chk.add_CheckedChanged({ if ($chk.Checked) { User-Change 'hide_console' '1' } else { User-Change 'hide_console' '0' } }.GetNewClosure())
        Add-Setter 'hide_console' ({ param($v) $chk.Checked = ($v -eq '1') }.GetNewClosure())
        $card.Controls.Add($chk)
        $htip = $byId['hide_console'].help
        if ($htip -eq '') { $htip = 'Hidden: silent start, progress and errors go to logs\ultimo.log. Reopen settings with Freak-Settings.cmd.' }
        $chkInfo = New-Info ($htip + "`r`n`r`nVariable: HIDE_CONSOLE")
        $card.Controls.Add($chkInfo)
    }
    $bm = New-Object System.Windows.Forms.Button
    $bm.Text = 'Mouse aiming...'; $bm.Size = New-Object System.Drawing.Size(160, 34)
    Style-Button $bm $cAccent ([System.Drawing.Color]::White); $bm.Font = $fBold
    $bm.add_Click({ Show-MouseDialog })
    $card.Controls.Add($bm)
    $bmInfo = New-Info 'Opens the mouse aiming window: the mouse moves the game''s right stick (camera). Set sensitivity, camera boost, deadzone, invert Y, enable it and choose the on/off key, with a 3D simulator that uses the same formula as the emulator. Saved to input.ini.'
    $card.Controls.Add($bmInfo)
    $card.Controls.Add($lblMouseSummary); $lblMouseSummary.AutoSize = $true
    Update-MouseSummary
    $extra = New-Object System.Collections.ArrayList
    $card.Tag = @{ inline = $true; chk = $chk; chkInfo = $chkInfo; bm = $bm; bmInfo = $bmInfo; extra = $extra }
    return $card
}
function Layout-Inline($card, [int]$w) {
    $t = $card.Tag
    $card.Width = $w
    $rx = [math]::Max(560, $w - 12 - 210)
    if ($t.chk) {
        $t.chk.Location = New-Object System.Drawing.Point($rx, 36)
        $t.chkInfo.Location = New-Object System.Drawing.Point(($t.chk.Left + $t.chk.PreferredSize.Width + 6), 39)
    }
    $t.bm.Location = New-Object System.Drawing.Point($rx, 68)
    $t.bmInfo.Location = New-Object System.Drawing.Point(($rx + 168), 76)
    $lblMouseSummary.MaximumSize = New-Object System.Drawing.Size([math]::Max(100, ($w - $rx - 10)), 0)
    $lblMouseSummary.Location = New-Object System.Drawing.Point($rx, 108)
    $y = 160
    foreach ($r in $t.extra) { Layout-Row $r ($w - 24); $r.Location = New-Object System.Drawing.Point(12, $y); $y += $r.Height + 4 }
    $card.Height = $y + 4
}

function New-Flow {
    $f = New-Object FreakFlow
    $f.Alpha = 35
    $f.Dock = 'Fill'; $f.FlowDirection = 'TopDown'; $f.WrapContents = $false; $f.AutoScroll = $true
    $f.SuspendLayout()
    $f.BackColor = $cBg; $f.Padding = New-Object System.Windows.Forms.Padding(10, 10, 10, 10)
    $fit = ({
        $w = $f.ClientSize.Width - 36
        if ($w -lt 400) { $w = 400 }
        $f.SuspendLayout()
        foreach ($c in $f.Controls) {
            $tg = $c.Tag
            if ($tg -is [hashtable] -and $tg.ContainsKey('lbl')) { Layout-Row $c $w }
            elseif ($tg -is [hashtable] -and $tg.ContainsKey('card')) { Layout-Card $c $w }
            elseif ($tg -is [hashtable] -and $tg.ContainsKey('inline')) { Layout-Inline $c $w }
            else { $c.Width = $w }
        }
        $f.ResumeLayout($true)
    }.GetNewClosure())
    $f.add_Resize($fit)
    $f.Tag = $fit
    return $f
}

# ----- mouse dialog (every control maps to a key the emulator really reads: crates\victory-hle\src\modules\gameinput.rs)
function Set-MouseFrom($en, $inv, $m, [string]$toggle) {
    $script:Mouse.Enabled = $(if ($en) { '1' } else { '0' })
    $script:Mouse.InvertY = $(if ($inv) { '1' } else { '0' })
    $script:Mouse.Sens = $m.Sens; $script:Mouse.Boost = $m.Boost; $script:Mouse.Dead = $m.Dead
    if ($toggle -ne '') { $script:Mouse.Toggle = $toggle }
    Update-MouseSummary
}
function Show-MouseDialog {
    $d = New-Object System.Windows.Forms.Form
    $d.Text = 'Mouse aiming'; $d.StartPosition = 'CenterParent'; $d.FormBorderStyle = 'FixedDialog'
    $d.MaximizeBox = $false; $d.MinimizeBox = $false; $d.ShowInTaskbar = $false
    $d.AutoScaleDimensions = New-Object System.Drawing.SizeF(96, 96); $d.AutoScaleMode = 'Dpi'
    $d.ClientSize = New-Object System.Drawing.Size(700, 590); $d.BackColor = $cBg; $d.ForeColor = $cText; $d.Font = $fUi
    $m = @{ Sens = $script:Mouse.Sens; Boost = $script:Mouse.Boost; Dead = $script:Mouse.Dead }
    $busy = @{ v = $false }
    $t = New-Label 'Mouse aiming' $fTitle $cText; $t.Location = New-Object System.Drawing.Point(20, 12); $d.Controls.Add($t)
    $sub = New-Label 'The mouse moves the right stick (camera). Hover or click the i buttons for what each setting does in the game.' $fSmall $cGrey
    $sub.Location = New-Object System.Drawing.Point(22, 52); $d.Controls.Add($sub)
    $cbEn = New-Object System.Windows.Forms.CheckBox
    $cbEn.Text = 'Enable mouse aiming'; $cbEn.AutoSize = $true; $cbEn.Location = New-Object System.Drawing.Point(24, 82); $cbEn.Font = $fBold
    $cbEn.Checked = IsOn $script:Mouse.Enabled; $d.Controls.Add($cbEn)
    $iEn = New-Info ('MouseEnabled. On: the mouse starts as the right stick when the game window has focus; the cursor is held at the middle of the window (hold Alt to release it). Off: the mouse does not aim, but its buttons still work (left = RT, right = LT). The on/off key below switches this while playing.')
    $iEn.Location = New-Object System.Drawing.Point((24 + $cbEn.PreferredSize.Width + 6), 85); $d.Controls.Add($iEn)
    $cbInv = New-Object System.Windows.Forms.CheckBox
    $cbInv.Text = 'Invert Y (move mouse up = look down)'; $cbInv.AutoSize = $true; $cbInv.Location = New-Object System.Drawing.Point(24, 112)
    $cbInv.Checked = IsOn $script:Mouse.InvertY; $d.Controls.Add($cbInv)
    $iInv = New-Info 'MouseInvertY. Flips the vertical axis of the aiming stick. Off (default): mouse up = look up.'
    $iInv.Location = New-Object System.Drawing.Point((24 + $cbInv.PreferredSize.Width + 6), 115); $d.Controls.Add($iInv)
    $tl = New-Label 'On/off key in game' $fBold $cText; $tl.Location = New-Object System.Drawing.Point(24, 146); $d.Controls.Add($tl)
    $iTg = New-Info 'MouseToggle. A key pressed while playing that turns mouse aiming off and on again (frees the cursor). Default F4.'
    $iTg.Location = New-Object System.Drawing.Point((24 + $tl.PreferredWidth + 6), 148); $d.Controls.Add($iTg)
    $cmbT = New-Object System.Windows.Forms.ComboBox
    $cmbT.DropDownStyle = 'DropDownList'; $cmbT.Width = 110; $cmbT.BackColor = $cCard; $cmbT.ForeColor = $cText; $cmbT.FlatStyle = 'Flat'
    foreach ($n in 2..12) { [void]$cmbT.Items.Add('F' + $n) }
    $curT = ('' + $script:Mouse.Toggle).Trim()
    if ($curT -ne '' -and -not ($cmbT.Items -contains $curT.ToUpperInvariant())) { [void]$cmbT.Items.Add($curT) }
    $ti = $cmbT.Items.IndexOf($curT.ToUpperInvariant()); if ($ti -lt 0) { $ti = $cmbT.Items.IndexOf($curT) }; if ($ti -lt 0) { $ti = $cmbT.Items.IndexOf('F4') }
    $cmbT.SelectedIndex = $ti
    $cmbT.Location = New-Object System.Drawing.Point(230, 142); $d.Controls.Add($cmbT)

    $sliders = @{}
    $defs = @(
        @{ key = 'Sens'; title = 'Sensitivity'; min = 0.05; max = 20.0; scale = 100; dec = 2; y = 190
           tip = 'MouseSensitivity (0.05 to 20, game default 1.0). How far the stick moves per pixel of mouse movement: at 1.0 about 25 pixels in one poll push the stick all the way. Higher = the camera turns faster.' },
        @{ key = 'Boost'; title = 'Camera boost'; min = 0.5; max = 4.0; scale = 1000; dec = 3; y = 262
           tip = 'MouseCameraBoost (0.5 to 4, game default 1.0 = none). The first response to a swipe is unchanged, but the stick falls back more slowly, so one swipe turns the camera about this many times further.' },
        @{ key = 'Dead'; title = 'Deadzone'; min = 0.0; max = 0.9; scale = 1000; dec = 3; y = 334
           tip = 'MouseDeadzone (0 to 0.9, game default 0.05). A round dead zone on the stick: movement smaller than this is ignored, the rest is rescaled to the full range. Raise it if the view drifts or jitters.' }
    )
    foreach ($df in $defs) {
        $y = $df.y
        $l = New-Label $df.title $fBold $cText; $l.Location = New-Object System.Drawing.Point(24, $y); $d.Controls.Add($l)
        $ii = New-Info $df.tip; $ii.Location = New-Object System.Drawing.Point((24 + $l.PreferredWidth + 6), ($y + 2)); $d.Controls.Add($ii)
        $tb = New-Object System.Windows.Forms.TrackBar
        $tb.Minimum = [int]($df.min * $df.scale); $tb.Maximum = [int]($df.max * $df.scale); $tb.TickStyle = 'None'
        $tb.Location = New-Object System.Drawing.Point(20, ($y + 26)); $tb.Size = New-Object System.Drawing.Size(520, 30)
        $nu = New-Object System.Windows.Forms.NumericUpDown
        $nu.DecimalPlaces = 3; $nu.Minimum = [decimal]$df.min; $nu.Maximum = [decimal]$df.max; $nu.Increment = [decimal](1.0 / $df.scale)
        $nu.Width = 90; $nu.Location = New-Object System.Drawing.Point(560, ($y + 28)); $nu.BackColor = $cCard; $nu.ForeColor = $cText
        $d.Controls.Add($tb); $d.Controls.Add($nu)
        $key = $df.key; $scale = $df.scale
        $sliders[$key] = @{ tb = $tb; nu = $nu }
        $tb.add_ValueChanged(({
            if ($busy.v) { return }
            $busy.v = $true; $nu.Value = [decimal]($tb.Value / $scale); $m[$key] = [double]$nu.Value; $busy.v = $false
        }.GetNewClosure()))
        $nu.add_ValueChanged(({
            if ($busy.v) { return }
            $busy.v = $true
            $iv = [int][math]::Round([double]$nu.Value * $scale)
            if ($iv -lt $tb.Minimum) { $iv = $tb.Minimum }; if ($iv -gt $tb.Maximum) { $iv = $tb.Maximum }
            $tb.Value = $iv; $m[$key] = [double]$nu.Value; $busy.v = $false
        }.GetNewClosure()))
    }
    $setAll = {
        param($s, $b, $dz)
        foreach ($p in @(@('Sens', $s), @('Boost', $b), @('Dead', $dz))) {
            $sl = $sliders[$p[0]]
            $val = [decimal][math]::Min([double]$sl.nu.Maximum, [math]::Max([double]$sl.nu.Minimum, [double]$p[1]))
            $sl.nu.Value = $val
            $m[$p[0]] = [double]$val
        }
    }.GetNewClosure()
    & $setAll $m.Sens $m.Boost $m.Dead

    $pl = New-Label 'Quick presets:' $fBold $cText; $pl.Location = New-Object System.Drawing.Point(24, 418); $d.Controls.Add($pl)
    $x = 138
    foreach ($pp in @(@('Slow', 0.45, 1.2, 0.025), @('Launcher default', 0.81, 1.6, 0.017), @('Fast', 1.3, 2.2, 0.010), @('Game default', 1.0, 1.0, 0.05))) {
        $b = New-Object System.Windows.Forms.Button
        $b.Text = $pp[0]; $b.Size = New-Object System.Drawing.Size(128, 32); $b.Location = New-Object System.Drawing.Point($x, 413)
        Style-Button $b $cCard $cText
        $a = $pp
        $b.add_Click(({ & $setAll $a[1] $a[2] $a[3] }.GetNewClosure()))
        $d.Controls.Add($b); $x += 136
    }
    $bt = New-Object System.Windows.Forms.Button
    $bt.Text = 'Test in 3D simulator'; $bt.Size = New-Object System.Drawing.Size(200, 36); $bt.Location = New-Object System.Drawing.Point(24, 462)
    Style-Button $bt $cCard $cText
    $bt.add_Click({
        if (Test-Path -LiteralPath $SimPath) {
            try {
                $psi = New-Object System.Diagnostics.ProcessStartInfo($SimPath); $psi.UseShellExecute = $true
                [void][System.Diagnostics.Process]::Start($psi)
            } catch { [void][System.Windows.Forms.MessageBox]::Show("Could not open the simulator:`r`n" + $_.Exception.Message, $AppTitle) }
        } else { [void][System.Windows.Forms.MessageBox]::Show("Simulator not found:`r`n" + $SimPath, $AppTitle, 'OK', 'Warning') }
    }.GetNewClosure())
    $d.Controls.Add($bt)
    $iSim = New-Info 'Opens a small 3D scene in your browser that runs the same formula as the emulator, so you can feel the settings before playing. It also prints the values to use to match a given turning speed.'
    $iSim.Location = New-Object System.Drawing.Point(232, 472); $d.Controls.Add($iSim)

    $sv = New-Object System.Windows.Forms.Button
    $sv.Text = 'Save settings'; $sv.Size = New-Object System.Drawing.Size(160, 40); $sv.Location = New-Object System.Drawing.Point(24, 530)
    Style-Button $sv $cAccent ([System.Drawing.Color]::White); $sv.Font = $fBold; $d.Controls.Add($sv)
    $iSv = New-Info ('Writes these mouse settings to ' + $InputIni + ' right now (other lines of that file are kept), so the feel in the game matches what you tested. OK keeps them for this session and they are written when you press PLAY.')
    $iSv.Location = New-Object System.Drawing.Point(192, 542); $d.Controls.Add($iSv)
    $stat = New-Label '' $fBold $cGreen; $stat.Location = New-Object System.Drawing.Point(220, 541); $d.Controls.Add($stat)
    $sv.add_Click(({
        try {
            Set-MouseFrom $cbEn.Checked $cbInv.Checked $m ('' + $cmbT.SelectedItem)
            Save-InputIni
            $stat.ForeColor = $cGreen; $stat.Text = 'Saved'
        } catch { $stat.ForeColor = $cAmber; $stat.Text = 'Could not save: ' + $_.Exception.Message }
    }.GetNewClosure()))
    $ok = New-Object System.Windows.Forms.Button
    $ok.Text = 'OK'; $ok.Size = New-Object System.Drawing.Size(110, 40); $ok.Location = New-Object System.Drawing.Point(450, 530)
    Style-Button $ok $cGreen ([System.Drawing.Color]::White); $ok.DialogResult = 'OK'; $d.Controls.Add($ok)
    $cn = New-Object System.Windows.Forms.Button
    $cn.Text = 'Cancel'; $cn.Size = New-Object System.Drawing.Size(110, 40); $cn.Location = New-Object System.Drawing.Point(570, 530)
    Style-Button $cn $cCard $cText; $cn.DialogResult = 'Cancel'; $d.Controls.Add($cn)
    $d.AcceptButton = $ok; $d.CancelButton = $cn
    if ($env:FREAK_UI_MOUSE) {   # dev hook: screenshot, no blocking window
        $d.Show($form); [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 300; [System.Windows.Forms.Application]::DoEvents()
        $bmp = New-Object System.Drawing.Bitmap($d.Width, $d.Height)
        $d.DrawToBitmap($bmp, (New-Object System.Drawing.Rectangle(0, 0, $d.Width, $d.Height)))
        if ($env:FREAK_UI_SHOT) { $bmp.Save((Join-Path $env:FREAK_UI_SHOT 'mouse-dialog.png'), [System.Drawing.Imaging.ImageFormat]::Png) }
        $bmp.Dispose()
        if ($env:FREAK_UI_MOUSE -eq 'save') { $sv.PerformClick() }
        $d.Hide(); $d.Dispose(); return
    }
    if ($d.ShowDialog($form) -eq 'OK') { Set-MouseFrom $cbEn.Checked $cbInv.Checked $m ('' + $cmbT.SelectedItem) }
    $d.Dispose()
}

# ----- Detect my PC (dialog + button handler)
function Show-DetectDialog([string]$text) {
    $hook = ('' + $env:FREAK_UI_DETECT).ToLowerInvariant()
    $d = New-Object System.Windows.Forms.Form
    $d.Text = 'Detect my PC'; $d.StartPosition = 'CenterParent'; $d.FormBorderStyle = 'FixedDialog'
    $d.MaximizeBox = $false; $d.MinimizeBox = $false; $d.ShowInTaskbar = $false
    $d.AutoScaleDimensions = New-Object System.Drawing.SizeF(96, 96); $d.AutoScaleMode = 'Dpi'
    $d.ClientSize = New-Object System.Drawing.Size(700, 560); $d.BackColor = $cBg; $d.ForeColor = $cText; $d.Font = $fUi
    $t = New-Label 'Detect my PC' $fTitle $cText; $t.Location = New-Object System.Drawing.Point(20, 12); $d.Controls.Add($t)
    $sb = New-Label 'Nothing is changed until you press Apply. Only system information was read.' $fSmall $cGrey
    $sb.Location = New-Object System.Drawing.Point(22, 50); $d.Controls.Add($sb)
    $tx = New-Object System.Windows.Forms.TextBox
    $tx.Multiline = $true; $tx.ReadOnly = $true; $tx.ScrollBars = 'Vertical'; $tx.WordWrap = $true
    $tx.Font = New-Object System.Drawing.Font('Consolas', 9.5); $tx.BackColor = $cCard; $tx.ForeColor = $cText; $tx.BorderStyle = 'FixedSingle'
    $tx.Location = New-Object System.Drawing.Point(20, 78); $tx.Size = New-Object System.Drawing.Size(660, 400)
    $tx.Text = $text; $tx.Select(0, 0); $d.Controls.Add($tx)
    $ap = New-Object System.Windows.Forms.Button
    $ap.Text = 'Apply'; $ap.Size = New-Object System.Drawing.Size(130, 40); $ap.Location = New-Object System.Drawing.Point(410, 496)
    Style-Button $ap $cGreen ([System.Drawing.Color]::White); $ap.Font = $fBold; $ap.DialogResult = 'OK'; $d.Controls.Add($ap)
    $cn = New-Object System.Windows.Forms.Button
    $cn.Text = 'Cancel'; $cn.Size = New-Object System.Drawing.Size(130, 40); $cn.Location = New-Object System.Drawing.Point(550, 496)
    Style-Button $cn $cCard $cText; $cn.Font = $fBold; $cn.DialogResult = 'Cancel'; $d.Controls.Add($cn)
    $tips.SetToolTip($ap, 'Sets the recommended preset and settings. Xbox/PC buttons, console, mouse aiming and Skip frames are not changed.')
    $d.AcceptButton = $ap; $d.CancelButton = $cn
    if ($hook -eq 'apply' -or $hook -eq 'cancel') {   # dev hook: no blocking window
        if ($env:FREAK_UI_SHOT) {
            $d.Show($form); [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 300; [System.Windows.Forms.Application]::DoEvents()
            $bmp = New-Object System.Drawing.Bitmap($d.Width, $d.Height)
            $d.DrawToBitmap($bmp, (New-Object System.Drawing.Rectangle(0, 0, $d.Width, $d.Height)))
            $bmp.Save((Join-Path $env:FREAK_UI_SHOT 'detect-dialog.png'), [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
            $d.Hide()
        }
        $d.Dispose()
        return $hook
    }
    $r = $d.ShowDialog($form)
    $d.Dispose()
    if ($r -eq 'OK') { return 'apply' }
    return 'cancel'
}
function Write-DetectLog([string]$msg) {
    if ($env:FREAK_UI_DETECT_LOG) { try { [System.IO.File]::AppendAllText($env:FREAK_UI_DETECT_LOG, $msg + "`r`n") } catch { } }
}
function Invoke-DetectPc {
    if ($script:DetectBusy) { return }
    $script:DetectBusy = $true
    $oldCur = $form.Cursor; $form.Cursor = [System.Windows.Forms.Cursors]::WaitCursor
    $btnDetect.Enabled = $false; $btnDetect.Text = 'Detecting...'
    try { $r = Invoke-Detector $true }
    finally {
        $form.Cursor = $oldCur; $btnDetect.Text = 'Detect my PC'
        $btnDetect.Enabled = (Test-Path -LiteralPath (Get-DetectorPath) -PathType Leaf)
        $script:DetectBusy = $false
    }
    if (-not $r.ok) {
        Write-DetectLog ('detect=error ' + $r.error)
        if (-not $env:FREAK_UI_DETECT) { [void][System.Windows.Forms.MessageBox]::Show($r.error, $AppTitle, 'OK', 'Warning') }
        return
    }
    $plan = Get-DetectPlan $r.hw
    $text = Get-DetectText $r.hw $plan
    $ans = Show-DetectDialog $text
    if ($ans -eq 'apply') {
        $n = Apply-Detected $r.hw
        Push-All
        Refresh-PresetUi
        Write-DetectLog ('detect=applied preset=' + $script:CurPreset + ' settings=' + $n)
    } else { Write-DetectLog ('detect=cancelled preset=' + $script:CurPreset) }
    if ($env:FREAK_UI_DETECT_LOG) { Write-DetectLog $text }
}

# ----- header
$header = New-Glass 120
$header.Dock = 'Top'; $header.Height = 112
$ttl = New-Label 'Freakshow' $fTitle $cText; $ttl.Location = New-Object System.Drawing.Point(18, 6); $header.Controls.Add($ttl)
$sub = New-Label 'GTA VI launcher - pick a preset, tweak a group if you want, then press PLAY.   Lower / Off = more FPS - Higher = nicer image' $fSmall $cGrey; $sub.Location = New-Object System.Drawing.Point(22, 42); $header.Controls.Add($sub)
$px = 20
$presetTips = @()
foreach ($p in $Model.presets) {
    $b = New-Object System.Windows.Forms.Button
    $b.Text = $p.label; $b.Size = New-Object System.Drawing.Size(140, 38); $b.Location = New-Object System.Drawing.Point($px, 64)
    Style-Button $b $cCard $cText; $b.Font = $fBold
    $presetTips += ($p.label + ': ' + $p.help)
    $presetId = $p.id
    $b.add_Click(({
        Apply-Preset $Model $presetId
        $script:GroupSel = @{}
        Push-All
        Refresh-PresetUi
    }.GetNewClosure()))
    $header.Controls.Add($b); $presetButtons[$p.id] = $b; $px += 150
}
$presetInfo = New-Info (($presetTips -join "`r`n`r`n") + "`r`n`r`nA preset sets every basic option that has a preset value; groups and options can be changed afterwards (the label then shows Custom).")
$presetInfo.Location = New-Object System.Drawing.Point(($px + 2), 74); $header.Controls.Add($presetInfo)
$lblMode.Location = New-Object System.Drawing.Point(($px + 26), 72); $header.Controls.Add($lblMode)

$script:DetectBusy = $false
$btnDetect = New-Object System.Windows.Forms.Button
$btnDetect.Text = 'Detect my PC'; $btnDetect.Size = New-Object System.Drawing.Size(130, 38); $btnDetect.Anchor = 'Top,Right'
Style-Button $btnDetect (C '#34507f') ([System.Drawing.Color]::White); $btnDetect.Font = $fBold
$detTip = 'Reads your CPU, GPU, VRAM, RAM and game disk (read-only: it only reads system information, changes nothing and sends nothing). Then it shows the recommended preset and settings and asks Apply / Cancel. Xbox/PC buttons, console, mouse aiming and Skip frames are never changed.'
if (Test-Path -LiteralPath (Get-DetectorPath) -PathType Leaf) { $btnDetect.add_Click({ Invoke-DetectPc }) }
else { $btnDetect.Enabled = $false; $detTip = 'Not available: tools\Detect-Hardware.ps1 was not found, so this button is disabled. ' + $detTip }
$header.Controls.Add($btnDetect)
$detInfo = New-Info $detTip; $header.Controls.Add($detInfo)

# Interactive map: opens a fixed URL in the default browser (sends nothing of yours); the icon comes from assets\map-icon.png
$MapUrl = 'https://www.gtabase.com/pt/gta-6/mapa/'
$script:MapIconPath = Join-Path (Join-Path $PSScriptRoot 'assets') 'map-icon.png'
$script:MapIconStamp = ''
function New-MapPinIcon {
    $bmp = New-Object System.Drawing.Bitmap(26, 26)
    $g = [System.Drawing.Graphics]::FromImage($bmp); $g.SmoothingMode = 'AntiAlias'
    $br = New-Object System.Drawing.SolidBrush((C '#ee5a3c'))
    $g.FillPolygon($br, @((New-Object System.Drawing.Point(6, 15)), (New-Object System.Drawing.Point(20, 15)), (New-Object System.Drawing.Point(13, 25))))
    $g.FillEllipse($br, 4, 2, 18, 18)
    $g.FillEllipse([System.Drawing.Brushes]::White, 9, 7, 8, 8)
    $g.Dispose(); $br.Dispose()
    return $bmp
}
function New-ScaledIcon([string]$path) {
    $fs = [System.IO.File]::OpenRead($path)
    try { $src = [System.Drawing.Image]::FromStream($fs) } finally { $fs.Dispose() }
    try {
        $k = 26.0 / [math]::Max($src.Width, $src.Height)
        $w = [math]::Max(1, [int][math]::Round($src.Width * $k)); $h = [math]::Max(1, [int][math]::Round($src.Height * $k))
        $bmp = New-Object System.Drawing.Bitmap($w, $h, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        $g.InterpolationMode = 'HighQualityBicubic'; $g.SmoothingMode = 'HighQuality'; $g.PixelOffsetMode = 'HighQuality'; $g.CompositingQuality = 'HighQuality'
        $g.Clear([System.Drawing.Color]::Transparent)
        $g.DrawImage($src, 0, 0, $w, $h); $g.Dispose()
        return $bmp
    } finally { $src.Dispose() }
}
function Update-MapIcon {
    $stamp = 'builtin'
    if (Test-Path -LiteralPath $script:MapIconPath -PathType Leaf) { $fi = Get-Item -LiteralPath $script:MapIconPath; $stamp = ('' + $fi.LastWriteTimeUtc.Ticks + '/' + $fi.Length) }
    if ($stamp -eq $script:MapIconStamp) { return }
    $img = $null
    if ($stamp -ne 'builtin') { try { $img = New-ScaledIcon $script:MapIconPath } catch { return } }   # file half written: try again later
    if (-not $img) { $img = New-MapPinIcon }
    $old = $btnMap.Image; $btnMap.Image = $img; if ($old) { $old.Dispose() }
    $script:MapIconStamp = $stamp
}
$btnMap = New-Object System.Windows.Forms.Button
$btnMap.Text = 'Interactive map'; $btnMap.Size = New-Object System.Drawing.Size(170, 36); $btnMap.Anchor = 'Top,Right'
Style-Button $btnMap $cCard $cText; $btnMap.Font = $fBold
$btnMap.ImageAlign = 'MiddleLeft'; $btnMap.TextAlign = 'MiddleCenter'; $btnMap.TextImageRelation = 'ImageBeforeText'
$btnMap.Padding = New-Object System.Windows.Forms.Padding(8, 0, 6, 0)
$btnMap.add_Click({
    if ($env:FREAK_UI_NOOPEN) { Write-DetectLog ('map=noopen ' + $MapUrl); return }
    try {
        $psi = New-Object System.Diagnostics.ProcessStartInfo($MapUrl); $psi.UseShellExecute = $true
        [void][System.Diagnostics.Process]::Start($psi)
    } catch { [void][System.Windows.Forms.MessageBox]::Show("Could not open the browser:`r`n" + $_.Exception.Message, $AppTitle, 'OK', 'Warning') }
})
$header.Controls.Add($btnMap)
$mapInfo = New-Info 'Opens the GTA VI interactive map in your web browser (gtabase.com). Needs internet.'; $header.Controls.Add($mapInfo)
Update-MapIcon
$script:mapTimer = New-Object System.Windows.Forms.Timer; $script:mapTimer.Interval = 2000
$script:mapTimer.add_Tick({ try { Update-MapIcon } catch { } })
$script:mapTimer.Start()

$placeHeader = {
    $W = $header.ClientSize.Width
    $btnDetect.Location = New-Object System.Drawing.Point(($W - $btnDetect.Width - 18), 64)
    $detInfo.Location = New-Object System.Drawing.Point(($btnDetect.Left - 24), 74)
    $btnMap.Location = New-Object System.Drawing.Point(($W - $btnMap.Width - 18), 8)
    $mapInfo.Location = New-Object System.Drawing.Point(($btnMap.Left - 24), 17)
}
$header.add_Resize($placeHeader)
& $placeHeader

# ----- footer
$footer = New-Glass 165
$footer.Dock = 'Bottom'; $footer.Height = 92
$chkNo = New-Object System.Windows.Forms.CheckBox
$chkNo.Text = "Don't show this screen again (I have the game running well)"; $chkNo.AutoSize = $true
$chkNo.Location = New-Object System.Drawing.Point(18, 10); $chkNo.Font = $fBold
$chkNo.BackColor = [System.Drawing.Color]::Transparent; $chkNo.Checked = ($script:ShowOnStart -eq '0'); $footer.Controls.Add($chkNo)
$infoNo = New-Info 'When ticked, the game starts straight away next time (a 3-second countdown lets you press C to open this screen). You can always reopen the settings by pressing C during the countdown or running Freak-Settings.cmd.'
$infoNo.Location = New-Object System.Drawing.Point((18 + $chkNo.PreferredSize.Width + 8), 12); $footer.Controls.Add($infoNo)
$btnPlay = New-Object System.Windows.Forms.Button
$btnPlay.Text = 'PLAY'; $btnPlay.Size = New-Object System.Drawing.Size(200, 56); $btnPlay.Anchor = 'Top,Right'
Style-Button $btnPlay $cGreen ([System.Drawing.Color]::White); $btnPlay.Font = $fBig
$btnCancel = New-Object System.Windows.Forms.Button
$btnCancel.Text = 'Cancel'; $btnCancel.Size = New-Object System.Drawing.Size(110, 36); $btnCancel.Anchor = 'Top,Right'
Style-Button $btnCancel $cCard $cText
$footer.Controls.Add($btnPlay); $footer.Controls.Add($btnCancel)

$placeButtons = {
    $btnPlay.Anchor = 'Top,Right'; $btnCancel.Anchor = 'Top,Right'
    $btnPlay.Location = New-Object System.Drawing.Point(($footer.ClientSize.Width - $btnPlay.Width - 24), 18)
    $btnCancel.Location = New-Object System.Drawing.Point(($btnPlay.Left - $btnCancel.Width - 14), 28)
}
$footer.add_Resize($placeButtons)
& $placeButtons
$btnCancel.add_Click({ $script:ExitCode = 2; $form.Close() })
$btnPlay.add_Click({
    try {
        if ($chkNo.Checked) { $script:ShowOnStart = '0' } else { $script:ShowOnStart = '1' }
        Save-State $Model
        Save-Env $Model
        try { Save-InputIni } catch { [void][System.Windows.Forms.MessageBox]::Show("Could not save the mouse settings (input.ini):`r`n" + $_.Exception.Message, $AppTitle, 'OK', 'Warning') }
        $script:ExitCode = 0
        $form.Close()
    } catch {
        [void][System.Windows.Forms.MessageBox]::Show("Could not save the settings:`r`n" + $_.Exception.Message, $AppTitle, 'OK', 'Error')
    }
})

# ----- tabs: Main (groups) + All options (every option, search)
$tabStrip = New-Glass 135
$tabStrip.Dock = 'Top'; $tabStrip.Height = 42
$tabHost = New-Glass 0
$tabHost.Dock = 'Fill'
$form.Controls.Add($tabHost); $form.Controls.Add($tabStrip); $form.Controls.Add($header); $form.Controls.Add($footer)
$tabHost.BringToFront()
$script:TabPages = New-Object System.Collections.ArrayList
$script:TabButtons = New-Object System.Collections.ArrayList
$script:TabIds = New-Object System.Collections.ArrayList
$script:TabBuilt = @{}
function Select-Tab([int]$i) {
    for ($k = 0; $k -lt $script:TabPages.Count; $k++) {
        $script:TabPages[$k].Visible = ($k -eq $i)
        $b = $script:TabButtons[$k]
        if ($k -eq $i) { $b.BackColor = $cAccent; $b.ForeColor = [System.Drawing.Color]::White } else { $b.BackColor = $cCard; $b.ForeColor = $cText }
    }
    Ensure-Tab $i
}
function Ensure-Tab([int]$i) {
    $id = $script:TabIds[$i]
    if ($script:TabBuilt.ContainsKey($id)) { return }
    $script:TabBuilt[$id] = $true
    $fl = $flows[$id]
    if (-not $fl) { return }
    $old = $form.Cursor; $form.Cursor = [System.Windows.Forms.Cursors]::WaitCursor
    if ($id -eq 'main') {
        $inl = New-InlineCard
        foreach ($g in $Model.groups) {
            if ($g.inline) {
                foreach ($o in $g.all) {
                    if ($o.kind -eq 'special' -or $o.id -eq 'hide_console') { continue }
                    $r = New-Row $o $false; $inl.Controls.Add($r); [void]$inl.Tag.extra.Add($r)
                }
            }
        }
        $fl.Controls.Add($inl)
        foreach ($g in $Model.groups) {
            if ($g.inline -or $g.opts.Count -eq 0) { continue }
            $fl.Controls.Add((New-GroupCard $g))
        }
    }
    else {
        foreach ($g in $Model.groups) {
            foreach ($o in $g.all) {
                if ($o.kind -eq 'special' -or $o.id -eq 'mouse_config') { continue }
                $r = New-Row $o $true
                $fl.Controls.Add($r)
                [void]$script:AdvRows.Add($r)
            }
        }
    }
    $fl.ResumeLayout($true)
    & $fl.Tag
    Push-All
    $form.Cursor = $old
}
$flows = @{}
foreach ($t in @(@{ id = 'main'; label = 'Main' }, @{ id = 'all'; label = 'All options (search)' })) {
    $pg = New-Glass 0
    $pg.Dock = 'Fill'; $pg.Visible = $false
    $tb = New-Object System.Windows.Forms.Button
    $tb.Text = $t.label; $tb.Size = New-Object System.Drawing.Size(190, 30); $tb.Location = New-Object System.Drawing.Point((10 + 196 * $script:TabButtons.Count), 6)
    Style-Button $tb $cCard $cText; $tb.Font = $fBold
    $tabIndex = $script:TabButtons.Count
    $tb.add_Click(({ Select-Tab $tabIndex }.GetNewClosure()))
    $tabStrip.Controls.Add($tb); [void]$script:TabButtons.Add($tb)
    if ($t.id -eq 'all') {
        $top = New-Glass 150
        $top.Dock = 'Top'; $top.Height = 48
        $sl = New-Label 'Search:' $fBold $cText; $sl.Location = New-Object System.Drawing.Point(14, 14); $top.Controls.Add($sl)
        $search = New-Object System.Windows.Forms.TextBox
        $search.Location = New-Object System.Drawing.Point(80, 11); $search.Width = 320; $search.BackColor = $cCard; $search.ForeColor = $cText; $search.BorderStyle = 'FixedSingle'
        $top.Controls.Add($search)
        $rb = New-Object System.Windows.Forms.Button
        $rb.Text = 'Reset to defaults'; $rb.Size = New-Object System.Drawing.Size(150, 30); $rb.Location = New-Object System.Drawing.Point(420, 9)
        Style-Button $rb $cCard $cText; $top.Controls.Add($rb)
        $fl = New-Flow
        $pg.Controls.Add($fl); $pg.Controls.Add($top); $fl.BringToFront()
        $flows[$t.id] = $fl
        $search.add_TextChanged(({
            $q = $search.Text.Trim().ToLowerInvariant()
            $fl.SuspendLayout()
            foreach ($r in $script:AdvRows) {
                $o = $r.Tag.opt
                $gl = ''
                if ($script:GroupById.ContainsKey($o.group)) { $gl = $script:GroupById[$o.group].label.ToLowerInvariant() }
                $r.Visible = ($q -eq '' -or $o.label.ToLowerInvariant().Contains($q) -or $o.name.ToLowerInvariant().Contains($q) -or $o.id.ToLowerInvariant().Contains($q) -or $gl.Contains($q))
            }
            $fl.ResumeLayout()
        }.GetNewClosure()))
        $rb.add_Click({
            $a = [System.Windows.Forms.MessageBox]::Show('Reset ALL options to their defaults?', $AppTitle, 'YesNo', 'Question')
            if ($a -eq 'Yes') { Reset-Defaults $Model; $script:GroupSel = @{}; Push-All; Mark-Custom }
        })
    }
    else {
        $fl = New-Flow
        $pg.Controls.Add($fl)
        $flows[$t.id] = $fl
    }
    $tabHost.Controls.Add($pg); [void]$script:TabPages.Add($pg); [void]$script:TabIds.Add($t.id)
}

# option rows of every group are built lazily (Details / All options)
Select-Tab 0
Push-All
if ($script:CurPreset -ne 'custom' -and -not ($Model.presets | Where-Object { $_.id -eq $script:CurPreset })) { $script:CurPreset = 'custom' }
Refresh-PresetUi

$bgPath = Join-Path (Join-Path $PSScriptRoot 'assets') 'background.jpg'
try {
    if (Test-Path -LiteralPath $bgPath) {
        $img = [System.Drawing.Image]::FromFile($bgPath)
        [Backdrop]::Src = New-Object System.Drawing.Bitmap($img)
        $img.Dispose()
    }
} catch { [Backdrop]::Src = $null }
[Backdrop]::Host = $form
[Backdrop]::Rebuild($form.ClientSize)
$form.add_Resize({ [Backdrop]::Rebuild($form.ClientSize); $form.Invalidate($true) })
function Save-Shot([string]$name) {
    $full = New-Object System.Drawing.Bitmap($form.Width, $form.Height)
    $form.DrawToBitmap($full, (New-Object System.Drawing.Rectangle(0, 0, $form.Width, $form.Height)))
    $o2 = $form.PointToScreen((New-Object System.Drawing.Point(0, 0)))
    $dx = $o2.X - $form.Left; $dy = $o2.Y - $form.Top
    $crop = $full.Clone((New-Object System.Drawing.Rectangle($dx, $dy, $form.ClientSize.Width, $form.ClientSize.Height)), $full.PixelFormat)
    $crop.Save((Join-Path $env:FREAK_UI_SHOT ($name + '.png')), [System.Drawing.Imaging.ImageFormat]::Png); $crop.Dispose(); $full.Dispose()
}
$form.add_Shown({
    $form.Activate()
    $script:Ready = $true
    $script:ShownMs = $script:SW.ElapsedMilliseconds
    if ($env:FREAK_UI_TIMING) { [System.IO.File]::WriteAllText($env:FREAK_UI_TIMING, "shown_ms=$($script:ShownMs)`r`n") }
    if ($env:FREAK_UI_SHOT -or $env:FREAK_UI_DUMP -or $env:FREAK_UI_AUTOPLAY -or $env:FREAK_UI_DETECT -or $env:FREAK_UI_MOUSE) {   # dev self-test hooks
        $script:tm = New-Object System.Windows.Forms.Timer; $script:tm.Interval = 700
        $script:tm.add_Tick({
            $script:tm.Stop()
            try {
                if ($env:FREAK_UI_DUMP) {
                    $lines = @()
                    $form.WindowState = 'Normal'
                    foreach ($cs in @(@(980, 720), @(820, 560), @(1500, 900), @(0, 0))) {
                        if ($cs[0] -eq 0) { $form.WindowState = 'Maximized' } else { $form.ClientSize = New-Object System.Drawing.Size($cs[0], $cs[1]) }
                        for ($n = 0; $n -lt 4; $n++) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 80 }
                        if ($env:FREAK_UI_SHOT) { Save-Shot ('size-{0}x{1}' -f $form.ClientSize.Width, $form.ClientSize.Height) }
                        $inside = $footer.ClientRectangle.Contains($btnPlay.Bounds) -and $footer.ClientRectangle.Contains($btnCancel.Bounds)
                        $lines += ("client={0}x{1} footer={2} play={3} cancel={4} playVisible={5} insideFooter={6}" -f $form.ClientSize.Width, $form.ClientSize.Height, $footer.Bounds, $btnPlay.Bounds, $btnCancel.Bounds, $btnPlay.Visible, $inside)
                    }
                    [System.IO.File]::WriteAllText($env:FREAK_UI_DUMP, (($lines -join "`r`n") + "`r`n"))
                    $form.WindowState = 'Normal'; $form.ClientSize = New-Object System.Drawing.Size(980, 720)
                }
                if ($env:FREAK_UI_MODE) {   # dev hook: "group=mode,group=mode" (like clicking the master buttons)
                    foreach ($pair in $env:FREAK_UI_MODE.Split(',')) { $kv = $pair.Split('='); if ($kv.Count -eq 2) { Apply-GroupMode $kv[0] $kv[1] } }
                    [System.Windows.Forms.Application]::DoEvents()
                }
                if ($env:FREAK_UI_MOUSE) { Show-MouseDialog }
                if ($env:FREAK_UI_DETECT) { Invoke-DetectPc; [System.Windows.Forms.Application]::DoEvents() }   # dev hook: apply|cancel, no blocking dialog
                if ($env:FREAK_UI_SHOT) {
                    for ($i = 0; $i -lt $script:TabPages.Count; $i++) {
                        Select-Tab $i; [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 300; [System.Windows.Forms.Application]::DoEvents()
                        Save-Shot ("tab$i")
                    }
                    # main tab again with the CPU group's Details open (FREAK_UI_OPEN = group id, default cpu)
                    $og = $env:FREAK_UI_OPEN; if (-not $og) { $og = 'cpu' }
                    Select-Tab 0
                    Set-GroupOpen $og $true
                    [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 300; [System.Windows.Forms.Application]::DoEvents()
                    Save-Shot 'tab0-details'
                    $script:ExitCode = 2; $form.Close()
                }
                if ($env:FREAK_UI_AUTOPLAY -eq 'play') { $btnPlay.PerformClick() }
                elseif ($env:FREAK_UI_AUTOPLAY -eq 'cancel') { $btnCancel.PerformClick() }
                elseif ($env:FREAK_UI_DUMP -or $env:FREAK_UI_DETECT -or $env:FREAK_UI_MOUSE) { $script:ExitCode = 2; $form.Close() }
            } catch { [System.IO.File]::WriteAllText($env:TEMP + '\freak-ui-error.txt', ($_ | Out-String)); $script:ExitCode = 2; $form.Close() }
        })
        $script:tm.Start()
    }
})
$form.ActiveControl = $btnPlay
try {
    [void]$form.ShowDialog()
}
catch {
    [void][System.Windows.Forms.MessageBox]::Show("Launcher error:`r`n" + $_.Exception.Message, $AppTitle, 'OK', 'Error')
    $script:ExitCode = 2
}
exit $script:ExitCode
