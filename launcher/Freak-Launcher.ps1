<#
  Freakshow - GTA VI launcher (start screen)
  PowerShell 5.1 + WinForms. Run with -STA.
  Usage:
    Freak-Launcher.ps1                          open the window (exit 0 = PLAY, 10 = PLAY after the shader warm-up view, 2 = cancelled/closed)
    Freak-Launcher.ps1 -Headless -Preset balanced   write state + env files without a window
    Freak-Launcher.ps1 -WarmOnly                  show only the "Preparing shaders" view (warm-up with progress; exit 10 = start the game, 2 = cancelled)
    Freak-Launcher.ps1 -Check                   validate options.json (+ options-extra.json) (exit 1 on problems)
    Freak-Launcher.ps1 -Headless -Detect        run tools\Detect-Hardware.ps1 and apply its preset + variables (no window)
    -Root <path>       override the freakshow folder (default: parent of this script's folder)
    -OptionsFile <p>   override the options.json path (testing)
    -ExtraFile <p>     override the options-extra.json path (default: options-extra.json next to the options file, if it exists)
  Env: FREAK_INPUT_INI overrides the input.ini path (default %LOCALAPPDATA%\VIctory\input.ini)
       VICTORY_MENU_FILE overrides the in-game menu's file (default %LOCALAPPDATA%\VIctory\menu-settings.txt)
  Sync: values of the game = launcher-env.cmd + menu-settings.txt (the F1 menu file). The window reads that file when it opens (and when it changes) and PLAY writes all 21 menu keys to it;
  the previous file is copied to menu-settings.<seconds>.bak. -Preset accepts very_low|low|medium|high|very_high (aliases performance|balanced|quality|ultra). See launcher\CONTRACT.md.

  The window shows GROUPS (see launcher\CONTRACT.md): each group has a master selector
  (Off / Default / Max FPS / Max quality ...) and a collapsible "Details" with every option of the group.
  The "All options" tab lists every option (with variable names) and a search box.
#>
param(
    [switch]$Headless,
    [string]$Preset = '',
    [switch]$Check,
    [switch]$Detect,
    [switch]$WarmOnly,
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
# The in-game F1 menu saves its choices here (KEY=value lines; an empty value removes the variable); the emulator applies them OVER this screen's choices.
if ($env:VICTORY_MENU_FILE) { $MenuSettings = $env:VICTORY_MENU_FILE }
else { $MenuSettings = Join-Path (Join-Path $env:LOCALAPPDATA 'VIctory') 'menu-settings.txt' }

# "Preparing shaders" view (used after PLAY and by -WarmOnly)
$WarmViewFile = Join-Path $PSScriptRoot 'Warm-View.ps1'
if (Test-Path -LiteralPath $WarmViewFile) { . $WarmViewFile }

# -WarmOnly: only the progress view (hidden console + "show this screen at start" off). Exit 10 = start the game, 2 = cancelled.
if ($WarmOnly) {
    Add-Type -TypeDefinition 'using System.Runtime.InteropServices; public static class FreakNativeW { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }' -ErrorAction SilentlyContinue
    try { [void][FreakNativeW]::SetProcessDPIAware() } catch { }
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing
    [System.Windows.Forms.Application]::EnableVisualStyles()
    if (-not (Get-Command Start-WarmView -ErrorAction SilentlyContinue)) { exit 0 }
    $script:ExitCode = 2
    $wf = New-Object System.Windows.Forms.Form
    $wf.Text = 'Freakshow - preparing shaders'
    $wf.AutoScaleDimensions = New-Object System.Drawing.SizeF(96, 96)
    $wf.AutoScaleMode = 'Dpi'
    $wf.ClientSize = New-Object System.Drawing.Size(760, 440)
    $wf.StartPosition = 'CenterScreen'
    $wf.BackColor = [System.Drawing.ColorTranslator]::FromHtml('#17121f')
    $wf.TopMost = $true
    $wf.add_Shown({ $wf.Activate(); Start-WarmView $wf $Root { param($c) $script:ExitCode = $c; $wf.Close() } -Disabled:($env:AQUECER -eq '0' -or $env:FREAK_UI_NOWARM_VIEW -eq '1') })
    [void]$wf.ShowDialog()
    exit $script:ExitCode
}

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
    $model = @{ presets = @(); tabs = @(); groups = @(); options = @(); extraCount = 0; nav = @(); chips = @(); warnings = @() }
    if (-not (Test-Path -LiteralPath $path)) {
        [void]$problems.Add("options file not found: $path")
        return @{ Model = $model; Problems = $problems }
    }
    $raw = Read-Json $path $problems 'options.json'
    if ($null -eq $raw) { return @{ Model = $model; Problems = $problems } }
    $srcs = @(@{ raw = $raw; src = 'options.json' })
    # option_overrides (options.json only): id -> fields laid over that option, whichever file defines it (lets this file relabel,
    # regroup or re-word an option that lives in options-extra.json without editing that file)
    $ovr = @{}; $ovrUsed = @{}
    $ovRaw = Prop $raw 'option_overrides' $null
    if ($ovRaw) { foreach ($pp in $ovRaw.PSObject.Properties) { $ovr[$pp.Name] = $pp.Value } }
    if ($extraPath -and ((Split-Path -Leaf $extraPath) -ne (Split-Path -Leaf $path)) -and (Test-Path -LiteralPath $extraPath)) {
        $xr = Read-Json $extraPath $problems 'options-extra.json'
        if ($null -ne $xr) { $srcs += , @{ raw = $xr; src = 'options-extra.json' } }
    }
    foreach ($loopName in 'options-loop.json', 'options-loop2.json', 'options-loop3.json', 'options-loop4.json', 'options-loop5.json', 'options-loop6.json', 'options-loop7a.json', 'options-loop7b.json', 'options-loop7c.json', 'options-loop7d.json', 'options-loop7e.json', 'options-loop7f.json', 'options-loop7g.json', 'options-loop8a.json', 'options-loop8c.json', 'options-loop8b.json', 'options-loop8d.json', 'options-loop9j.json', 'options-loop9i.json', 'options-loop9h.json', 'options-loop9g.json', 'options-loop9e.json', 'options-loop9d.json', 'options-loop9c.json', 'options-loop8g.json', 'options-loop8e.json', 'options-loop8f.json', 'options-loop8h.json', 'options-loop9a.json', 'options-loop9b.json', 'options-loop9f.json') {
        $loopPath = Join-Path (Split-Path -Parent $path) $loopName
        if ((Split-Path -Leaf $path) -eq 'options.json' -and (Test-Path -LiteralPath $loopPath)) {
            $lr = Read-Json $loopPath $problems $loopName
            if ($null -ne $lr) { $srcs += , @{ raw = $lr; src = 'options-extra.json' } }
        }
    }
    # options-menu.json (round 8): the F1 menu replica (rows, choices, key maps) and the option MOUSE AND KEYBOARD
    $model.menu = @{ keys = @(); switchKeys = @(); varOpt = @{}; rows = @(); bindings = @() }
    $menuPath = Join-Path (Split-Path -Parent $path) 'options-menu.json'
    if ((Split-Path -Leaf $path) -eq 'options.json' -and (Test-Path -LiteralPath $menuPath)) {
        $mr = Read-Json $menuPath $problems 'options-menu.json'
        if ($null -ne $mr) {
            $srcs += , @{ raw = $mr; src = 'options-extra.json' }
            $mm = Prop $mr 'menu' $null
            if ($mm) {
                $model.menu.keys = @(@(Prop $mm 'keys' @()) | ForEach-Object { ToS $_ })
                $model.menu.switchKeys = @(@(Prop $mm 'switch_keys' @()) | ForEach-Object { ToS $_ })
                $vo = Prop $mm 'var_option' $null
                if ($vo) { foreach ($pp in $vo.PSObject.Properties) { $model.menu.varOpt[$pp.Name] = ToS $pp.Value } }
                foreach ($r in @(Prop $mm 'rows' @())) {
                    $row = @{ label = (ToS (Prop $r 'label' '')); gray = [bool](Prop $r 'gray' $false); live = [bool](Prop $r 'live' $false); only = (ToS (Prop $r 'only' '')); tip = (ToS (Prop $r 'tip' ''))
                        options = @(@(Prop $r 'options' @()) | ForEach-Object { ToS $_ }); vars = @(@(Prop $r 'vars' @()) | ForEach-Object { ToS $_ }); choices = @() }
                    foreach ($c in @(Prop $r 'choices' @())) {
                        $cm = [ordered]@{}; $cs = [ordered]@{}
                        $a = Prop $c 'menu' $null; if ($a) { foreach ($pp in $a.PSObject.Properties) { $cm[$pp.Name] = ToS $pp.Value } }
                        $b = Prop $c 'set' $null; if ($b) { foreach ($pp in $b.PSObject.Properties) { $cs[$pp.Name] = ToS $pp.Value } }
                        $row.choices += , @{ label = (ToS (Prop $c 'label' '')); menu = $cm; set = $cs }
                    }
                    $model.menu.rows += , $row
                }
                foreach ($bd in @(Prop $mm 'bindings' @())) { $model.menu.bindings += , @{ name = (ToS (Prop $bd 'name' '')); label = (ToS (Prop $bd 'label' '')); def = (ToS (Prop $bd 'default' '')) } }
            }
        }
    }
    foreach ($p in @(Prop $raw 'presets' @())) {
        $pl =ToS (Prop $p 'label' '')
        $model.presets += , @{ id = (ToS (Prop $p 'id' '')); label = $pl; help = (ToS (Prop $p 'help' '')); short = (ToS (Prop $p 'short' $pl.ToUpperInvariant())); inherit = (ToS (Prop $p 'inherit' '')) }
    }
    # top navigation (window tabs) and summary chips: data driven, options.json only
    foreach ($nv in @(Prop $raw 'nav' @())) { $model.nav += , @{ id = (ToS (Prop $nv 'id' '')); label = (ToS (Prop $nv 'label' (ToS (Prop $nv 'id' '')))) } }
    if ($model.nav.Count -eq 0) { foreach ($nv in @('play', 'graphics', 'performance', 'system', 'tools')) { $model.nav += , @{ id = $nv; label = $nv.ToUpperInvariant() } } }
    foreach ($ch in @(Prop $raw 'summary_chips' @())) {
        $cm = @{}; $lb = Prop $ch 'labels' $null
        if ($lb) { foreach ($pp in $lb.PSObject.Properties) { $cm[$pp.Name] = ToS $pp.Value } }
        $model.chips += , @{ option = (ToS (Prop $ch 'option' '')); text = (ToS (Prop $ch 'text' '{label}')); labels = $cm
            hide = @(@(Prop $ch 'hide_values' @()) | ForEach-Object { ToS $_ }); tip = (ToS (Prop $ch 'tip' '')) }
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
            $gm = @{ id = $gid; label = (ToS (Prop $g 'label' $gid)); help = (ToS (Prop $g 'help' '')); modes = @(); modeLabels = @{}; nav = (ToS (Prop $g 'nav' 'performance'))
                off = (ToS (Prop $g 'off' 'all')).ToLowerInvariant(); inline = [bool](Prop $g 'inline' $false); rows = [bool](Prop $g 'rows' $false); slot = (ToS (Prop $g 'slot' '')); opts = @(); all = @(); src = $s.src }
            foreach ($m in @(Prop $g 'modes' @())) {
                $ms = (ToS $m).ToLowerInvariant()
                if ($KnownModes -notcontains $ms) { [void]$problems.Add("[group $gid] unknown mode '$ms' (known: $($KnownModes -join ', '))") }
                elseif ($gm.modes -notcontains $ms) { $gm.modes += $ms }
            }
            if (-not $gm.inline -and -not $gm.rows -and $gm.modes.Count -eq 0) { $gm.modes = @('default') }
            if ($gm.rows -and $gm.inline) { [void]$problems.Add("[group $gid] 'rows' and 'inline' cannot both be set (rows groups follow the presets, inline ones never do)") }
            $ml = Prop $g 'mode_labels' $null
            if ($ml) { foreach ($pp in $ml.PSObject.Properties) { $gm.modeLabels[$pp.Name] = ToS $pp.Value } }
            if ($gm.off -ne 'all' -and $gm.off -ne 'experimental') { [void]$problems.Add("[group $gid] unknown off policy '$($gm.off)' (all | experimental)") }
            $model.groups += , $gm
        }
    }
    $navOk = @($model.nav | ForEach-Object { $_.id })
    foreach ($gm2 in $model.groups) { if ($navOk -notcontains $gm2.nav -or $gm2.nav -eq 'play') { [void]$problems.Add("[group $($gm2.id)] unknown nav tab '$($gm2.nav)' (known: $(($navOk | Where-Object { $_ -ne 'play' }) -join ', '))") } }
    if (-not $groupSeen.ContainsKey('advanced')) {
        $model.groups += , @{ id = 'advanced'; label = 'Diagnostics & advanced'; help = 'Options without a group.'; modes = @('default'); modeLabels = @{}; nav = 'performance'
            off = 'all'; inline = $false; rows = $false; slot = ''; opts = @(); all = @(); src = 'builtin' }
        $groupSeen['advanced'] = $true
    }

    # ---- options
    $seen = @{}
    foreach ($s in $srcs) {
        foreach ($r in @(Prop $s.raw 'options' @())) {
            $id = ToS (Prop $r 'id' '')
            if ($ovr.ContainsKey($id)) {
                $ovrUsed[$id] = $true
                foreach ($pp in $ovr[$id].PSObject.Properties) { $r | Add-Member -NotePropertyName $pp.Name -NotePropertyValue $pp.Value -Force }
            }
            $tabGiven = (ToS (Prop $r 'tab' '')) -ne ''
            $grp = ToS (Prop $r 'group' '')
            if ($grp -eq '') { if ($id -eq 'prompts' -and $groupSeen.ContainsKey('interface')) { $grp = 'interface' } else { $grp = 'advanced' } }
            $o = @{
                id = $id; tab = (ToS (Prop $r 'tab' 'advanced')); group = $grp; nav = (ToS (Prop $r 'nav' '')); label = (ToS (Prop $r 'label' $id)); help = (ToS (Prop $r 'help' ''))
                kind = (ToS (Prop $r 'kind' 'choice')).ToLowerInvariant(); name = (ToS (Prop $r 'name' ''))
                default = (ToS (Prop $r 'default' '')); values = @(); min = 0.0; max = 0.0; step = 1.0
                presets = @{}; modes = @{}; effect = (ToS (Prop $r 'effect' '')).ToLowerInvariant(); risk = (ToS (Prop $r 'risk' 'safe')).ToLowerInvariant()
                level = (ToS (Prop $r 'level' 'basic')).ToLowerInvariant(); requires = (ToS (Prop $r 'requires' ''))
                shader = [bool](Prop $r 'shader_cache' $false); input_ini = (ToS (Prop $r 'input_ini' '')); src = $s.src
                avail = [bool](Prop $r 'available' $true); note = (ToS (Prop $r 'unavailable_note' '')); order = (1000.0 + $model.options.Count); multi = $false
            }
            if ((ToS (Prop $r 'order' '')) -ne '') { $o.order = ParseD (ToS (Prop $r 'order' '')) 0 }
            if ($id -eq '') { [void]$problems.Add("[$($s.src)] an option has no id"); continue }
            if ($seen.ContainsKey($id)) { [void]$problems.Add("[$($s.src)] duplicate option id: $id"); continue }
            $seen[$id] = $true
            if ($KnownKinds -notcontains $o.kind) { [void]$problems.Add("[$id] unknown kind '$($o.kind)'") }
            if ($tabGiven -and $tabIds -notcontains $o.tab) { [void]$problems.Add("[$id] unknown tab '$($o.tab)'") }
            if (-not $groupSeen.ContainsKey($o.group)) { [void]$problems.Add("[$id] unknown group '$($o.group)'") }
            if ($o.effect -ne '' -and $KnownEffects -notcontains $o.effect) { [void]$problems.Add("[$id] unknown effect '$($o.effect)'") }
            if ($KnownRisks -notcontains $o.risk) { [void]$problems.Add("[$id] unknown risk '$($o.risk)'") }
            foreach ($v in @(Prop $r 'values' @())) {
                $ve = @(); $evr = Prop $v 'env' $null
                if ($evr) { $o.multi = $true; foreach ($ep in $evr.PSObject.Properties) { $ve += , @{ n = (ToS $ep.Name); v = (ToS $ep.Value) } } }
                $o.values += , @{ value = (ToS (Prop $v 'value' '')); label = (ToS (Prop $v 'label' (Prop $v 'value' ''))); env = $ve }
            }
            if ($o.multi) {   # value-level env: the selected value writes exactly its own NAME=value pairs (name is only for display)
                $nn = @(); foreach ($vv in $o.values) { foreach ($ee in $vv.env) { if ($nn -notcontains $ee.n) { $nn += $ee.n } } }
                $o.names = $nn
                if ($o.name -eq '') { $o.name = ($nn -join ', ') }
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
            if (-not $o.avail -and $o.note -eq '') { $o.note = 'NOT IMPLEMENTED YET: the emulator does not read this setting yet, so it is never written to launcher-env.cmd.' }
            if ($o.id -eq 'prompts') { $o.kind = 'special'; $o.default = NormPrompts $o.default }
            if ($o.level -ne 'basic' -and $o.level -ne 'advanced') { [void]$problems.Add("[$id] unknown level '$($o.level)'") }
            if ($s.src -ne 'options.json') { $model.extraCount++ }
            $model.options += , $o
        }
    }
    foreach ($k in $ovr.Keys) { if (-not $ovrUsed.ContainsKey($k)) { [void]$problems.Add("[option_overrides] unknown option id '$k'") } }
    # an option that requires an unavailable option is unavailable too (flip the one it needs and both come back)
    $byIdQ = @{}; foreach ($o in $model.options) { $byIdQ[$o.id] = $o }
    for ($pass = 0; $pass -lt 3; $pass++) {
        foreach ($o in $model.options) {
            if ($o.avail -and $o.requires -ne '' -and $byIdQ.ContainsKey($o.requires) -and -not $byIdQ[$o.requires].avail) {
                $o.avail = $false
                $o.note = 'NOT IMPLEMENTED YET: it only works together with "' + $byIdQ[$o.requires].label + '", which is not implemented yet. It is never written to launcher-env.cmd.'
            }
        }
    }
    # second pass: cross checks
    $varOwner = @{}
    foreach ($o in $model.options) {
        if (-not $o.avail) { continue }
        $nms = @($o.name); if ($o.multi) { $nms = $o.names }
        foreach ($nm in $nms) {
            if ($nm -eq '' -or $o.kind -eq 'special') { continue }
            if ($varOwner.ContainsKey($nm)) { $model.warnings += ("variable $nm is written by both '" + $varOwner[$nm] + "' and '" + $o.id + "' (the later line in launcher-env.cmd wins)") } else { $varOwner[$nm] = $o.id }
        }
    }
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
                $pInh = @($model.presets | Where-Object { $_.id -eq $presetId -and $_.inherit -ne '' }).Count -gt 0
                if (-not $pInh -and -not $o.presets.ContainsKey($presetId)) { [void]$problems.Add("[$id] missing value for preset '$presetId'") }
            }
        }
    }
    # the F1 menu replica: every row/choice must point at real options and real values; a render scale of 1.0 is never allowed (it closes the game on Series S)
    $byIdM = @{}; foreach ($o in $model.options) { $byIdM[$o.id] = $o }
    foreach ($row in $model.menu.rows) {
        foreach ($oid in $row.options) { if (-not $byIdM.ContainsKey($oid)) { [void]$problems.Add("[menu row $($row.label)] unknown option '$oid'") } }
        foreach ($c in $row.choices) {
            foreach ($k in $c.menu.Keys) { if ($model.menu.keys -notcontains $k) { [void]$problems.Add("[menu row $($row.label)] '$k' is not one of the 21 keys of the menu") } }
            foreach ($oid in $c.set.Keys) {
                if (-not $byIdM.ContainsKey($oid)) { [void]$problems.Add("[menu row $($row.label)] unknown option '$oid'"); continue }
                if (-not (Test-Val $byIdM[$oid] $c.set[$oid])) { [void]$problems.Add("[menu row $($row.label)] value '$($c.set[$oid])' is not valid for option '$oid'") }
            }
        }
    }
    if ($byIdM.ContainsKey('render_scale')) {
        $rs = $byIdM['render_scale']
        $rsv = @($rs.values | ForEach-Object { $_.value }) + @($rs.presets.Values) + @($rs.default)
        foreach ($x in $rsv) { $d1 = 0.0; if ([double]::TryParse([string]$x, [System.Globalization.NumberStyles]::Float, $Inv, [ref]$d1) -and $d1 -ge 0.99) { [void]$problems.Add("[render_scale] value '$x' is 1.0 or more: never on the Series S") } }
    }
    if (-not ($model.options | Where-Object { $_.id -eq 'prompts' })) {
        $pg = 'advanced'; if ($groupSeen.ContainsKey('interface')) { $pg = 'interface' }
        $model.options += , @{ id = 'prompts'; tab = 'controls'; nav = ''; group = $pg; label = 'On-screen buttons'; help = ''; kind = 'special'; name = 'USAR_ICONES_PC'
            default = 'xbox'; values = @(); min = 0.0; max = 0.0; step = 1.0; presets = @{}; modes = @{}; effect = 'input'; risk = 'safe'; level = 'basic'
            requires = ''; shader = $false; input_ini = ''; src = 'builtin'; avail = $true; note = ''; order = 99999.0; multi = $false }
    }
    return @{ Model = $model; Problems = $problems }
}

# ---- groups: membership, master values
$script:GroupById = @{}
function Build-GroupOpts($model) {
    $by = @{}
    foreach ($g in $model.groups) { $g.opts = @(); $g.all = @(); $by[$g.id] = $g }
    # options sorted by their "order" (options without one keep file order, after the ones that have it)
    $sorted = @($model.options | Sort-Object -Property @{ Expression = { $_.order } }, @{ Expression = { [array]::IndexOf($model.options, $_) } })
    foreach ($o in $sorted) {
        if ($o.id -eq 'mouse_config') { continue }
        $g = $by[$o.group]
        if (-not $g) { $g = $by['advanced'] }
        $g.all += , $o
        # unavailable options never take part in a group's master buttons
        if ($o.kind -ne 'special' -and $o.id -ne 'prompts' -and $o.id -ne 'hide_console' -and -not $g.inline -and $o.avail) { $g.opts += , $o }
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
# advanced options that only VERY LOW touches (the experimental CPU savers, the expensive extras): they carry a "very_low" preset value;
# every other preset puts them back to their default value
function Test-PresetAdvOpt($o) {
    return ($o.level -eq 'advanced' -and $o.kind -ne 'special' -and $o.avail -and $o.presets.ContainsKey('very_low') -and -not (Test-InlineOpt $o))
}
function Get-PresetAdvVal($o, [string]$presetId) {
    if ($presetId -eq 'very_low') { return $o.presets['very_low'] }
    return $o.default
}
# old preset names (performance/balanced/quality/ultra) and loose spellings -> the id in options.json
function Resolve-PresetId([string]$p) {
    $s = ('' + $p).Trim().ToLowerInvariant().Replace('-', '_').Replace(' ', '_')
    switch ($s) {
        'performance' { return 'low' }
        'balanced' { return 'medium' }
        'quality' { return 'high' }
        'ultra' { return 'very_high' }
        'verylow' { return 'very_low' }
        'veryhigh' { return 'very_high' }
    }
    return $s
}
function Get-DefVal($o) {
    if ($o.presets.ContainsKey('medium')) { return $o.presets['medium'] }
    return $o.default
}
function Get-PresetVal($o, [string]$presetId) {
    $pid3 = $presetId; $guard = 0
    while ($pid3 -ne '' -and $guard -lt 6) {
        if ($o.presets.ContainsKey($pid3)) { return $o.presets[$pid3] }
        $nx = ''
        foreach ($pp in $Model.presets) { if ($pp.id -eq $pid3) { $nx = $pp.inherit } }
        $pid3 = $nx; $guard++
    }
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
        'fps' { return (Get-PresetVal $o 'very_low') }
        'quality' { return (Get-PresetVal $o 'high') }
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
$script:CurPreset = 'medium'
$script:FromMenu = @{}   # option id -> @{ was; vars }: values taken from the game's F1 menu file (menu-settings.txt) that differ from what this window had saved
$script:MenuSnap = @{}   # key -> value of the menu file the last time it was read or written by this window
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
        elseif (Test-PresetAdvOpt $o) { $script:Vals[$o.id] = Get-PresetAdvVal $o $presetId }
    }
    $script:CurPreset = $presetId
    $script:FromMenu = @{}   # a preset overrides what the in-game menu had changed; PLAY writes these values to the menu file
}
function Test-PresetMatch($model, [string]$presetId) {
    foreach ($o in $model.options) {
        if ((Test-PresetOpt $o) -and -not (ValEq $script:Vals[$o.id] (Get-PresetVal $o $presetId))) { return $false }
        if ((Test-PresetAdvOpt $o) -and -not (ValEq $script:Vals[$o.id] (Get-PresetAdvVal $o $presetId))) { return $false }
    }
    return $true
}
# the preset that matches the values now: the saved one if it still matches, else the first that does (VERY LOW ... VERY HIGH), else custom
function Resolve-CurrentPreset($model) {
    $cur = Resolve-PresetId $script:CurPreset
    if ($cur -ne 'custom' -and @($model.presets | Where-Object { $_.id -eq $cur }).Count -gt 0 -and (Test-PresetMatch $model $cur)) { return $cur }
    foreach ($p in $model.presets) { if (Test-PresetMatch $model $p.id) { return $p.id } }
    return 'custom'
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
        elseif ($k -eq 'preset') { $script:CurPreset = Resolve-PresetId $v }
        elseif ($k.StartsWith('opt.')) {
            $id = $k.Substring(4)
            if ($byId.ContainsKey($id)) {
                $o = $byId[$id]
                if (-not $o.avail) { continue }   # not implemented yet: always the default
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
# the NAME=value pairs launcher-env.cmd holds, in order (a later pair of a name wins); values are raw (the % of a value is doubled when written)
function Get-EnvPairs($model) {
    $pairs = New-Object System.Collections.ArrayList
    $byId = @{}
    foreach ($o in $model.options) { $byId[$o.id] = $o }
    foreach ($o in $model.options) {
        if ($o.id -eq 'mouse_config') { continue }
        if ($o.kind -eq 'special' -and $o.id -ne 'prompts') { continue }
        if (-not $o.avail) { continue }   # NOT IMPLEMENTED YET: never written
        if ($o.requires -ne '' -and $byId.ContainsKey($o.requires) -and -not (IsOn $script:Vals[$o.requires])) { continue }
        if ($o.multi) {   # the chosen value carries its own variables (e.g. DLSS on = VICTORY_DLSS + VICTORY_DLSS_MODE)
            if ($o.id -eq 'series_x_picture' -and [string]$script:Vals['console_profile'] -ne 'series-x') { continue }   # the 1440p switches only exist on the Series X profile
            foreach ($vv in $o.values) {
                if ($vv.value -ne [string]$script:Vals[$o.id]) { continue }
                foreach ($ee in $vv.env) {
                    $en = Clean-Ascii $ee.n; $ev = Clean-Ascii $ee.v
                    if ($en -ne '' -and $ev -ne '') { [void]$pairs.Add(@{ n = $en; v = $ev }) }
                }
            }
            continue
        }
        $name = Clean-Ascii $o.name
        if ($o.id -eq 'prompts') {
            if ($name -eq '') { $name = 'USAR_ICONES_PC' }
            if ((NormPrompts $script:Vals['prompts']) -eq 'pc') { $val = '1' } else { $val = '0' }
        }
        else { $val = Clean-Ascii ([string]$script:Vals[$o.id]) }
        if ($name -eq '' -or $val -eq '') { continue }
        [void]$pairs.Add(@{ n = $name; v = $val })
    }
    return , $pairs
}
function Save-Env($model) {
    $lines = @('@echo off')
    foreach ($p in (Get-EnvPairs $model)) { $lines += ('set "' + $p.n + '=' + $p.v.Replace('%', '%%') + '"') }
    Write-AsciiFile $EnvPath $lines
}
# ----- in-game menu overrides (menu-settings.txt): counted here, archived on request, never deleted by PLAY
function Get-MenuFileEntries {
    # KEY=value lines of the menu file (a later line of a key wins; an empty value is kept: it means "removed")
    $e = [ordered]@{}
    if (-not (Test-Path -LiteralPath $MenuSettings)) { return $e }
    try {
        foreach ($line in [System.IO.File]::ReadAllLines($MenuSettings)) {
            $t = $line.Trim()
            if ($t -eq '' -or $t.StartsWith('#') -or $t.StartsWith(';')) { continue }
            $i = $t.IndexOf('=')
            if ($i -gt 0) { $e[$t.Substring(0, $i).Trim()] = $t.Substring($i + 1).Trim() }
        }
    } catch { }
    return $e
}
function Get-MenuOverrideCount { return @((Get-MenuFileEntries).Keys).Count }
function Get-MenuFileStamp {
    if (-not (Test-Path -LiteralPath $MenuSettings)) { return 'none' }
    $fi = Get-Item -LiteralPath $MenuSettings
    return ('' + $fi.LastWriteTimeUtc.Ticks + '/' + $fi.Length)
}
function Archive-MenuFile([bool]$move) {
    # menu-settings.<unix seconds>.bak next to the file (a copy, or a move for RESET); nothing is ever deleted
    if (-not (Test-Path -LiteralPath $MenuSettings)) { return $null }
    $secs = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    $to = Join-Path (Split-Path -Parent $MenuSettings) ('menu-settings.' + $secs + '.bak')
    $n = 0; while (Test-Path -LiteralPath $to) { $n++; $to = Join-Path (Split-Path -Parent $MenuSettings) ('menu-settings.' + $secs + '.' + $n + '.bak') }
    if ($move) { Move-Item -LiteralPath $MenuSettings -Destination $to } else { Copy-Item -LiteralPath $MenuSettings -Destination $to }
    return $to
}
function Norm-MenuVal([string]$key, [string]$v) {
    if ($v -eq '0' -and $Model.menu.switchKeys -contains $key) { return '' }   # for the on/off variables 0 is the same as not set (the menu itself says so)
    return $v
}
function MenuValEq([string]$key, [string]$a, [string]$b) { return (ValEq (Norm-MenuVal $key $a) (Norm-MenuVal $key $b)) }

# What the game will have for each of the 21 variables of the F1 menu, from the values of this window (= launcher-env.cmd + the derivations Play-Freak.cmd makes).
function Get-MenuValues {
    $envMap = @{}
    foreach ($p in (Get-EnvPairs $Model)) { $envMap[$p.n] = $p.v }
    $r = [ordered]@{}
    foreach ($k in $Model.menu.keys) {
        $v = ''
        switch ($k) {
            'VICTORY_MENU_CONSOLE' { if ($envMap.ContainsKey('CONSOLA')) { $v = $envMap['CONSOLA'] } else { $v = 'series-s' } }
            'VICTORY_RENDER_SCALE' { if ($envMap.ContainsKey($k)) { $v = $envMap[$k] } elseif ($envMap.ContainsKey('ESCALA') -and $envMap['ESCALA'] -ne 'off') { $v = $envMap['ESCALA'] } }
            'VICTORY_OWN_UPSCALER' { if ($envMap.ContainsKey($k)) { $v = $envMap[$k] } elseif ($r['VICTORY_RENDER_SCALE'] -ne '') { $v = '1' } }
            'VICTORY_AMBIENT' {
                if ($envMap.ContainsKey($k)) { $v = $envMap[$k]; if ($v -eq '0') { $v = '' } }   # the window's Off (0) is the menu's OFF (removed)
                elseif ($envMap.ContainsKey('LUZ') -and $envMap['LUZ'] -eq 'plana') { $lv = '0.70'; if ($envMap.ContainsKey('LUZ_NIVEL')) { $lv = $envMap['LUZ_NIVEL'] }; $v = 'constant:' + $lv }
                else { $v = '0.8' }
            }
            'VICTORY_BVH_BUILDER' { if ($envMap.ContainsKey($k)) { $v = $envMap[$k] } elseif ($envMap.ContainsKey('LUZ') -and $envMap['LUZ'] -eq 'rt') { $v = '1' } }
            default { if ($envMap.ContainsKey($k)) { $v = $envMap[$k] } }
        }
        $r[$k] = Norm-MenuVal $k $v
    }
    return $r
}

# Writes the 21 keys of the F1 menu into menu-settings.txt so the game's menu shows exactly what this window shows. Comments, other lines and the order
# of the keys already in the file are kept; the previous file is copied to menu-settings.<seconds>.bak when something changes. Returns 'unchanged' | 'written'.
function Save-MenuSettings {
    if ($Model.menu.keys.Count -eq 0) { return 'unchanged' }
    $want = Get-MenuValues
    $cur = Get-MenuFileEntries
    $same = $true
    foreach ($k in $want.Keys) { if (-not $cur.Contains($k) -or -not (MenuValEq $k $cur[$k] $want[$k])) { $same = $false; break } }
    if ($same) { $script:MenuSnap = $cur; $script:MenuStamp = Get-MenuFileStamp; return 'unchanged' }
    $out = New-Object System.Collections.ArrayList
    $done = @{}
    if (Test-Path -LiteralPath $MenuSettings) {
        foreach ($line in [System.IO.File]::ReadAllLines($MenuSettings)) {
            $t = $line.Trim(); $i = $t.IndexOf('=')
            if ($t -ne '' -and -not $t.StartsWith('#') -and -not $t.StartsWith(';') -and $i -gt 0) {
                $k = $t.Substring(0, $i).Trim()
                if ($want.Contains($k)) {
                    if (-not $done.ContainsKey($k)) {
                        $done[$k] = $true
                        if (MenuValEq $k $t.Substring($i + 1).Trim() $want[$k]) { [void]$out.Add($line.TrimEnd()) } else { [void]$out.Add($k + '=' + $want[$k]) }
                    }
                    continue
                }
            }
            [void]$out.Add($line.TrimEnd())
        }
        [void](Archive-MenuFile $false)
    }
    else {
        [void]$out.Add("# Saved by the Freakshow start screen and by the F1 menu in the game. Applied OVER launcher-env.cmd at every start.")
        [void]$out.Add("# KEY=value; an empty value removes the variable. The start screen writes all 21 keys when you press PLAY, so both menus show the same.")
    }
    foreach ($k in $want.Keys) { if (-not $done.ContainsKey($k)) { [void]$out.Add($k + '=' + $want[$k]) } }
    $dir = Split-Path -Parent $MenuSettings
    if ($dir -and -not (Test-Path -LiteralPath $dir)) { [void](New-Item -ItemType Directory -Force -Path $dir) }
    $tmp = $MenuSettings + '.tmp'
    [System.IO.File]::WriteAllText($tmp, (($out -join "`r`n") + "`r`n"), [System.Text.Encoding]::ASCII)
    Move-Item -LiteralPath $tmp -Destination $MenuSettings -Force
    $script:MenuSnap = Get-MenuFileEntries
    $script:MenuStamp = Get-MenuFileStamp
    return 'written'
}

# one option takes a value from the menu file; remembers the old one (for "Use window values") when $mark
function Set-OptFromMenu([string]$oid, [string]$val, [bool]$mark, [string]$why) {
    $o = $null; foreach ($x in $Model.options) { if ($x.id -eq $oid) { $o = $x; break } }
    if (-not $o -or $o.kind -eq 'special') { return $false }
    if ($o.kind -eq 'toggle') { if (IsOn $val) { $val = '1' } else { $val = '0' } }
    elseif ($o.kind -eq 'number') { if ($val -ne '' -and -not (Test-Val $o $val)) { return $false } }
    elseif ($o.kind -eq 'choice') {
        $found = $false; foreach ($x in $o.values) { if (ValEq $x.value $val) { $val = $x.value; $found = $true; break } }
        if (-not $found) { $o.values += , @{ value = $val; label = ($(if ($val -eq '') { '(none)' } else { $val }) + ' (from in-game menu)'); env = @() } }
    }
    if (ValEq $script:Vals[$oid] $val) { return $false }
    if ($mark -and -not $script:FromMenu.ContainsKey($oid)) { $script:FromMenu[$oid] = @{ was = [string]$script:Vals[$oid]; why = $why } }
    $script:Vals[$oid] = $val
    return $true
}

# Reads menu-settings.txt and makes this window show what the game will use. $onlyChanged: only the keys that differ from the last snapshot
# (a reload while the window is open). Returns how many options changed.
function Import-MenuSettings([bool]$onlyChanged) {
    if ($Model.menu.keys.Count -eq 0) { return 0 }
    $entries = Get-MenuFileEntries
    $changedKeys = @{}
    foreach ($k in $entries.Keys) {
        if (-not ($Model.menu.keys -contains $k)) { continue }
        if ($onlyChanged -and $script:MenuSnap.Contains($k) -and $script:MenuSnap[$k] -eq $entries[$k]) { continue }
        $changedKeys[$k] = $true
    }
    $script:MenuSnap = $entries
    $script:MenuStamp = Get-MenuFileStamp
    if ($changedKeys.Count -eq 0) { return 0 }
    $n = 0
    $cur = Get-MenuValues
    foreach ($row in $Model.menu.rows) {
        if ($row.gray) { continue }
        $present = @($row.vars | Where-Object { $changedKeys.ContainsKey($_) })
        if ($present.Count -eq 0) { continue }
        $want = @{}
        foreach ($v in $row.vars) { if ($changedKeys.ContainsKey($v)) { $want[$v] = [string]$entries[$v] } else { $want[$v] = [string]$cur[$v] } }
        $eq = $true; foreach ($v in $row.vars) { if (-not (MenuValEq $v $want[$v] $cur[$v])) { $eq = $false; break } }
        if ($eq) { continue }
        $why = ($present | ForEach-Object { $_ + '=' + $entries[$_] }) -join ', '
        $match = $null
        foreach ($c in $row.choices) {
            $ok = $true; foreach ($v in $row.vars) { if (-not (MenuValEq $v ([string]$c.menu[$v]) $want[$v])) { $ok = $false; break } }
            if ($ok) { $match = $c; break }
        }
        if ($match) { foreach ($oid in $match.set.Keys) { if (Set-OptFromMenu $oid $match.set[$oid] $true $why) { $n++ } } }
        else {   # a value no line of the menu offers (hand edit, a flat light "constant:0.70"...): each variable on its own option
            foreach ($v in $present) {
                if ($v -eq 'VICTORY_NATIVE_1440P' -or $v -eq 'VICTORY_RENDER_1080P') {
                    $sx = '4k'
                    if (-not (MenuValEq 'VICTORY_NATIVE_1440P' '' $want['VICTORY_NATIVE_1440P'])) { $sx = '1440' } elseif (-not (MenuValEq 'VICTORY_RENDER_1080P' '' $want['VICTORY_RENDER_1080P'])) { $sx = '1080to1440' }
                    if (Set-OptFromMenu 'series_x_picture' $sx $true $why) { $n++ }
                }
                elseif ($Model.menu.varOpt.ContainsKey($v)) { if (Set-OptFromMenu $Model.menu.varOpt[$v] $want[$v] $true $why) { $n++ } }
            }
        }
        $cur = Get-MenuValues
    }
    return $n
}
# "Use window values": the rows taken from the game's menu go back to what this window had saved
function Revert-MenuMarks {
    foreach ($id in @($script:FromMenu.Keys)) { $script:Vals[$id] = $script:FromMenu[$id].was }
    $script:FromMenu = @{}
}
function Clear-MenuOverrides {
    # RESET IN-GAME OVERRIDES: the file is moved aside (menu-settings.<seconds>.bak); PLAY writes it again from the window values.
    $to = Archive-MenuFile $true
    $script:MenuSnap = [ordered]@{}; $script:MenuStamp = Get-MenuFileStamp
    return $to
}
function Update-MenuOverrides {
    $d = $script:Play
    if (-not $d.lblOv) { return }
    $n = $script:FromMenu.Count
    if ($n -eq 0) { $d.lblOv.Text = 'In-game menu (F1): same as this window'; $d.lblOv.ForeColor = (C '#e6e0ee'); $d.btnClearOv.Visible = $false }
    else { $d.lblOv.Text = 'In-game menu (F1): ' + $n + ' value(s) shown from the game''s menu (marked "from in-game menu")'; $d.lblOv.ForeColor = (C '#ffd27a'); $d.btnClearOv.Visible = $true }
    if ($d.dock) { Layout-Play $true }
    if (Get-Command Update-MenuMarks -ErrorAction SilentlyContinue) { Update-MenuMarks }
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
        $na = @($Model.options | Where-Object { -not $_.avail } | ForEach-Object { $_.id })
        Write-Output ("unavailable (never written): {0}: {1}" -f $na.Count, ($na -join ', '))
        foreach ($w in $Model.warnings) { Write-Output ("WARNING: " + $w) }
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
Apply-Preset $Model 'medium'
Load-State $Model
# what the game's F1 menu saved (menu-settings.txt) is shown as the game will use it; the preset that lights up is recomputed from the values
try { [void](Import-MenuSettings $false) } catch { }
$script:CurPreset = Resolve-CurrentPreset $Model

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
        if ($o.kind -eq 'special' -or $o.risk -ne 'safe' -or -not $o.avail -or (Test-InlineOpt $o)) { continue }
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
    $presetId = Resolve-PresetId (ToS (Prop $rec 'preset' ''))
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
    $pid2 = Resolve-PresetId (ToS (Prop $rec 'preset' ''))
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
        $Preset = Resolve-PresetId $Preset
        if ($ids -notcontains $Preset) { Write-Output "Unknown preset '$Preset' (known: $($ids -join ', '); old names performance, balanced, quality, ultra also work)"; exit 2 }
        Apply-Preset $Model $Preset
    }
    if ($Detect) {
        $dr = Invoke-Detector $false
        if (-not $dr.ok) { Write-Output ('Detect failed: ' + $dr.error); exit 3 }
        $dn = Apply-Detected $dr.hw
        Write-Output ('Detected: preset=' + $script:CurPreset + ', ' + $dn + ' settings applied')
    }
    $script:CurPreset = Resolve-CurrentPreset $Model
    Save-State $Model
    Save-Env $Model
    $ms = Save-MenuSettings
    Write-Output "Wrote $StatePath and $EnvPath; in-game menu file $MenuSettings ($ms); preset=$($script:CurPreset)"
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
            g.InterpolationMode = System.Drawing.Drawing2D.InterpolationMode.HighQualityBilinear;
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
    public int GradA0 = -1, GradA1 = 0, GradA2 = 0; public float GradPos = 0.2f; public Color GradTint = Color.FromArgb(12, 6, 22);
    public FreakPanel() { SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true); }
    protected override void OnPaintBackground(PaintEventArgs e) {
        Backdrop.Paint(this, e.Graphics, Alpha, Tint);
        if (GradA0 >= 0 && Height > 2 && Width > 0) {
            Rectangle r = new Rectangle(0, 0, Width, Height);
            using (System.Drawing.Drawing2D.LinearGradientBrush lb = new System.Drawing.Drawing2D.LinearGradientBrush(new Rectangle(0, -1, Width, Height + 2), Color.FromArgb(GradA0, GradTint), Color.FromArgb(GradA2, GradTint), 90f)) {
                System.Drawing.Drawing2D.ColorBlend cb = new System.Drawing.Drawing2D.ColorBlend(3);
                cb.Positions = new float[] { 0f, GradPos, 1f };
                cb.Colors = new Color[] { Color.FromArgb(GradA0, GradTint), Color.FromArgb(GradA1, GradTint), Color.FromArgb(GradA2, GradTint) };
                lb.InterpolationColors = cb;
                e.Graphics.FillRectangle(lb, r);
            }
        }
    }
}
public class RoundBtn : Control {
    public int Radius = 9; public bool Gradient; public Color C1 = Color.FromArgb(232, 68, 122), C2 = Color.FromArgb(245, 136, 58);
    public Color Border = Color.Transparent; public Image Icon; public bool Hot, Down;
    public RoundBtn() {
        SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.SupportsTransparentBackColor | ControlStyles.Selectable, true);
        TabStop = true; Cursor = Cursors.Hand; Size = new Size(100, 34); Font = new Font("Segoe UI Semibold", 10f);
    }
    public void PerformClick() { if (Enabled) OnClick(EventArgs.Empty); }
    protected override void OnMouseEnter(EventArgs e) { Hot = true; Invalidate(); base.OnMouseEnter(e); }
    protected override void OnMouseLeave(EventArgs e) { Hot = false; Down = false; Invalidate(); base.OnMouseLeave(e); }
    protected override void OnMouseDown(MouseEventArgs e) { if (e.Button == MouseButtons.Left) { Down = true; Focus(); Invalidate(); } base.OnMouseDown(e); }
    protected override void OnMouseUp(MouseEventArgs e) { bool was = Down; Down = false; Invalidate(); base.OnMouseUp(e); if (was && e.Button == MouseButtons.Left && ClientRectangle.Contains(e.Location)) PerformClick(); }
    protected override void OnGotFocus(EventArgs e) { Invalidate(); base.OnGotFocus(e); }
    protected override void OnLostFocus(EventArgs e) { Invalidate(); base.OnLostFocus(e); }
    protected override void OnEnabledChanged(EventArgs e) { Invalidate(); base.OnEnabledChanged(e); }
    protected override bool IsInputKey(Keys k) { return k == Keys.Enter || k == Keys.Space || base.IsInputKey(k); }
    protected override void OnKeyDown(KeyEventArgs e) { if (e.KeyCode == Keys.Space || e.KeyCode == Keys.Enter) { PerformClick(); e.Handled = true; } base.OnKeyDown(e); }
    public static System.Drawing.Drawing2D.GraphicsPath Round(RectangleF r, float rad) {
        System.Drawing.Drawing2D.GraphicsPath gp = new System.Drawing.Drawing2D.GraphicsPath(); float d = rad * 2;
        if (d > r.Height) d = r.Height; if (d > r.Width) d = r.Width;
        gp.AddArc(r.X, r.Y, d, d, 180, 90); gp.AddArc(r.Right - d, r.Y, d, d, 270, 90);
        gp.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90); gp.AddArc(r.X, r.Bottom - d, d, d, 90, 90); gp.CloseFigure(); return gp;
    }
    static Color Mix(Color c, int add) { return Color.FromArgb(c.A, Math.Min(255, Math.Max(0, c.R + add)), Math.Min(255, Math.Max(0, c.G + add)), Math.Min(255, Math.Max(0, c.B + add))); }
    protected override void OnPaint(PaintEventArgs e) {
        Graphics g = e.Graphics; g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias; g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.ClearTypeGridFit;
        RectangleF r = new RectangleF(0.5f, 0.5f, Width - 2, Height - 2);
        int lift = Hot ? 18 : 0; if (Down) lift = -14;
        using (System.Drawing.Drawing2D.GraphicsPath gp = Round(r, Radius)) {
            if (Gradient) {
                using (System.Drawing.Drawing2D.LinearGradientBrush lb = new System.Drawing.Drawing2D.LinearGradientBrush(new RectangleF(0, 0, Width, Height + 1), Mix(C1, lift), Mix(C2, lift), 0f)) g.FillPath(lb, gp);
            } else {
                Color bc = BackColor; if (bc.A > 0) using (SolidBrush b = new SolidBrush(Mix(bc, lift))) g.FillPath(b, gp);
            }
            if (Border.A > 0) using (Pen p = new Pen(Border, 1f)) g.DrawPath(p, gp);
            if (Focused) using (Pen p = new Pen(Color.FromArgb(235, 255, 255, 255), 1.5f)) using (System.Drawing.Drawing2D.GraphicsPath g2 = Round(new RectangleF(2.5f, 2.5f, Width - 6, Height - 6), Math.Max(2, Radius - 2))) g.DrawPath(p, g2);
        }
        float tx = 0, tw = Width;
        if (Icon != null) { int iy = (Height - Icon.Height) / 2; g.DrawImage(Icon, 10, iy, Icon.Width, Icon.Height); tx = Icon.Width + 12; tw = Width - tx; }
        using (StringFormat sf = new StringFormat()) {
            sf.Alignment = StringAlignment.Center; sf.LineAlignment = StringAlignment.Center; sf.Trimming = StringTrimming.EllipsisCharacter; sf.FormatFlags = StringFormatFlags.NoWrap;
            Color fc = Enabled ? ForeColor : Color.FromArgb(120, ForeColor);
            using (SolidBrush tb = new SolidBrush(fc)) g.DrawString(Text, Font, tb, new RectangleF(tx, 0, tw, Height + 1), sf);
        }
    }
}
public class NavTab : Control {
    public bool Active, Hot; public Color Accent = Color.FromArgb(232, 68, 122);
    public NavTab() {
        SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.SupportsTransparentBackColor | ControlStyles.Selectable, true);
        TabStop = true; Cursor = Cursors.Hand; BackColor = Color.Transparent; Font = new Font("Segoe UI Semibold", 10.5f);
    }
    public void FitWidth() { Size s = TextRenderer.MeasureText(Text, Font, new Size(600, 40), TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix); Width = s.Width + 14; }
    protected override void OnMouseEnter(EventArgs e) { Hot = true; Invalidate(); base.OnMouseEnter(e); }
    protected override void OnMouseLeave(EventArgs e) { Hot = false; Invalidate(); base.OnMouseLeave(e); }
    protected override void OnGotFocus(EventArgs e) { Invalidate(); base.OnGotFocus(e); }
    protected override void OnLostFocus(EventArgs e) { Invalidate(); base.OnLostFocus(e); }
    protected override bool IsInputKey(Keys k) { return k == Keys.Enter || k == Keys.Space || base.IsInputKey(k); }
    protected override void OnKeyDown(KeyEventArgs e) { if (e.KeyCode == Keys.Space || e.KeyCode == Keys.Enter) { OnClick(EventArgs.Empty); e.Handled = true; } base.OnKeyDown(e); }
    protected override void OnMouseUp(MouseEventArgs e) { base.OnMouseUp(e); if (e.Button == MouseButtons.Left && ClientRectangle.Contains(e.Location)) OnClick(EventArgs.Empty); }
    protected override void OnPaint(PaintEventArgs e) {
        Graphics g = e.Graphics; g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.ClearTypeGridFit; g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
        Color fc = Active ? Color.White : (Hot ? Color.White : Color.FromArgb(222, 226, 236));
        Size s = TextRenderer.MeasureText(Text, Font, new Size(600, 40), TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix);
        int x = (Width - s.Width) / 2, y = (Height - s.Height) / 2 - 3;
        TextRenderer.DrawText(g, Text, Font, new Point(x, y), fc, TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix);
        if (Active) using (SolidBrush b = new SolidBrush(Accent)) g.FillRectangle(b, x - 1, Height - 9, s.Width + 2, 3);
        else if (Hot) using (SolidBrush b = new SolidBrush(Color.FromArgb(110, Accent))) g.FillRectangle(b, x, Height - 9, s.Width, 2);
        if (Focused) using (Pen p = new Pen(Color.FromArgb(160, 255, 255, 255))) { p.DashStyle = System.Drawing.Drawing2D.DashStyle.Dot; g.DrawRectangle(p, 1, 3, Width - 3, Height - 8); }
    }
}
public class Pill : Control {
    public Pill() {
        SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.ResizeRedraw | ControlStyles.SupportsTransparentBackColor, true);
        BackColor = Color.Transparent; Font = new Font("Segoe UI Semibold", 8.5f); ForeColor = Color.White; Height = 26;
    }
    public void FitWidth() { Size s = TextRenderer.MeasureText(Text, Font, new Size(600, 40), TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix); Width = s.Width + 26; }
    protected override void OnPaint(PaintEventArgs e) {
        Graphics g = e.Graphics; g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias; g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.ClearTypeGridFit;
        using (System.Drawing.Drawing2D.GraphicsPath gp = RoundBtn.Round(new RectangleF(0.5f, 0.5f, Width - 2, Height - 2), 7)) {
            using (SolidBrush b = new SolidBrush(Color.FromArgb(185, 20, 14, 30))) g.FillPath(b, gp);
            using (Pen p = new Pen(Color.FromArgb(120, 255, 255, 255), 1f)) g.DrawPath(p, gp);
        }
        Size s = TextRenderer.MeasureText(Text, Font, new Size(600, 40), TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix);
        TextRenderer.DrawText(g, Text, Font, new Point((Width - s.Width) / 2, (Height - s.Height) / 2), ForeColor, TextFormatFlags.NoPadding | TextFormatFlags.NoPrefix);
    }
}
public class FreakFlow : FlowLayoutPanel {
    public int Alpha = 0; public Color Tint = Color.FromArgb(8, 14, 34);
    public FreakFlow() { SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true); }
    protected override void OnPaintBackground(PaintEventArgs e) { Backdrop.Paint(this, e.Graphics, Alpha, Tint); }
    protected override void OnScroll(ScrollEventArgs se) { base.OnScroll(se); Invalidate(true); }
    protected override void OnMouseWheel(MouseEventArgs me) { base.OnMouseWheel(me); Invalidate(true); }
}
public class InfoButton : Control {
    public bool Hot; public Color Accent = Color.FromArgb(232, 68, 122);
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
        Color fill = Hot ? Color.FromArgb(245, 136, 58) : Accent;
        using (SolidBrush b = new SolidBrush(fill)) g.FillEllipse(b, r);
        if (Focused) using (Pen p = new Pen(Color.White, 1.6f)) g.DrawEllipse(p, r);
        using (Font f = new Font("Segoe UI", 8.5f, FontStyle.Bold)) using (StringFormat sf = new StringFormat()) {
            sf.Alignment = StringAlignment.Center; sf.LineAlignment = StringAlignment.Center;
            using (SolidBrush tb = new SolidBrush(Hot ? Color.FromArgb(40, 16, 8) : Color.White))
                g.DrawString("i", f, tb, new RectangleF(0, 0, Width, Height + 1), sf);
        }
    }
}
'@
Load-Mouse

function C($hex) { return [System.Drawing.ColorTranslator]::FromHtml($hex) }
$cBg = C '#17121f'; $cPanel = C '#211a2c'; $cCard = C '#2f2639'; $cText = C '#f3eef6'; $cGrey = C '#d6cfe0'
$cSel = C '#5a2c4c'; $cAccent = C '#e8447a'; $cOrange = C '#f5883a'; $cTag = C '#ffb48a'; $cAmber = C '#f5b13d'; $cGreen = C '#2ea44f'; $cLine = C '#4a3f58'; $cRed = C '#ff5d5d'
$fUi = New-Object System.Drawing.Font('Segoe UI', 9.5)
$fSmall = New-Object System.Drawing.Font('Segoe UI', 8.5)
$fBold = New-Object System.Drawing.Font('Segoe UI Semibold', 10)
$fTitle = New-Object System.Drawing.Font('Segoe UI Semibold', 17)
$fBig = New-Object System.Drawing.Font('Segoe UI Semibold', 14)
$fBrand = New-Object System.Drawing.Font('Segoe UI Black', 15)
$fCap = New-Object System.Drawing.Font('Segoe UI Semibold', 8.5)
$fSmallB = New-Object System.Drawing.Font('Segoe UI Semibold', 9)
$fPlay = New-Object System.Drawing.Font('Segoe UI Black', 15)
$fStatus = New-Object System.Drawing.Font('Segoe UI Semibold', 11)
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
$form.Text = 'Freakshow'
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
    foreach ($k in @($presetButtons.Keys)) {
        $b = $presetButtons[$k]
        if ($k -eq $script:CurPreset) { $b.BackColor = $cAccent; $b.ForeColor = [System.Drawing.Color]::White; $b.Border = [System.Drawing.Color]::Transparent }
        else { $b.BackColor = [System.Drawing.Color]::FromArgb(200, 24, 18, 34); $b.ForeColor = $cText; $b.Border = (C '#7a6c8a') }
        $b.Invalidate()
    }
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
            if ($b.Tag -eq $m) { $b.BackColor = $cAccent; $b.ForeColor = [System.Drawing.Color]::White; $b.Border = [System.Drawing.Color]::Transparent }
            else { $b.BackColor = $cCard; $b.ForeColor = $cText; $b.Border = $cLine }
        }
        if ($m -eq '') { $ui.status.Text = '- custom (see Details)' } else { $ui.status.Text = '' }
    }
    Update-Chips
}
function Mark-Custom {
    Sync-Preset
    Refresh-Groups
}
function Update-Requires {
    foreach ($o in $Model.options) {
        if ($o.requires -ne '' -and $o.avail -and $script:RowRight.ContainsKey($o.id)) {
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
    if (-not $o.avail) { $tipText = $o.note + "`r`n`r`n" + $tipText }
    if ($o.name -ne '') { $tipText += "`r`n`r`nVariable: " + $o.name }
    if ($o.risk -ne 'safe') { $tipText += "`r`nRisk: " + $o.risk }
    $info = New-Info $tipText
    $row.Controls.Add($info)
    $stateTxt = ''
    if (-not $o.avail) { $stateTxt = $o.note.Split(':')[0].Trim().ToUpperInvariant() }
    if ($showName) {
        $gl = $o.group
        if ($script:GroupById.ContainsKey($o.group)) { $gl = $script:GroupById[$o.group].label }
        $pre = ''; if ($stateTxt -ne '') { $pre = '[' + $stateTxt + ']   ' }
        $nl = New-Label ($pre + 'variable: ' + $o.name + '   (id: ' + $id + ')   group: ' + $gl) $fSmall (C '#8e98aa')
        if ($stateTxt -ne '') { $nl.ForeColor = $cAmber }
        $row.Controls.Add($nl)
    }
    elseif ($stateTxt -ne '') {
        $nl = New-Label $stateTxt $fSmallB $cAmber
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
        $vals = New-Object System.Collections.ArrayList
        foreach ($x in $o.values) { [void]$vals.Add([string]$x.value) }
        $right.Controls.Add($cmb)
        $cmb.add_SelectedIndexChanged(({
            if ($cmb.SelectedIndex -ge 0) { User-Change $id $vals[$cmb.SelectedIndex] }
        }.GetNewClosure()))
        Add-Setter $id ({ param($v)
            if ($vals.IndexOf([string]$v) -lt 0) { [void]$vals.Add([string]$v); [void]$cmb.Items.Add($(if ([string]$v -eq '') { '(none)' } else { [string]$v }) + ' (from in-game menu)') }
            $cmb.SelectedIndex = $vals.IndexOf([string]$v) }.GetNewClosure())
        $ctl = $cmb
    }
    if ($o.avail) { $right.Controls.Add((New-MarkLabel @($id))) }
    if ($o.avail) {   # greyed rows carry no tags (the tooltip has the risk)
        if ($o.effect -ne '' -and $effectText.ContainsKey($o.effect)) { Add-Tag $right $effectText[$o.effect] $cTag }
        if ($o.risk -ne 'safe') { Add-Tag $right $o.risk $cAmber }
    }
    if (-not $o.avail) {   # greyed: cannot be changed, never written; the tooltip says why
        $right.Enabled = $false
        $lbl.ForeColor = (C '#9b94a8')
        $nt = $o.note
        foreach ($tc in @($row, $lbl, $right, $nl)) { if ($tc) { $tips.SetToolTip($tc, $nt) } }
    }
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
        $b = New-Object RoundBtn
        $txt = Get-ModeLabel $g $m
        $b.Text = $txt; $b.Tag = $m
        $b.Size = New-Object System.Drawing.Size(([System.Windows.Forms.TextRenderer]::MeasureText($txt, $fBold).Width + 26), 30)
        $b.BackColor = $cCard; $b.ForeColor = $cText; $b.Border = $cLine; $b.Font = $fBold
        $mode = $m
        $b.add_Click(({ Apply-GroupMode $gid $mode }.GetNewClosure()))
        $card.Controls.Add($b); [void]$btns.Add($b)
    }
    $det = New-Object RoundBtn
    $det.Text = 'Details ' + $arrDown; $det.Size = New-Object System.Drawing.Size(96, 30)
    $det.BackColor = $cCard; $det.ForeColor = $cText; $det.Border = $cLine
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
$script:PromptImgCache = @{}
function Get-PromptImage([string]$kind) {
    if (-not $script:PromptImgCache.ContainsKey($kind)) { $script:PromptImgCache[$kind] = New-PromptImage $kind }
    return $script:PromptImgCache[$kind]
}
function New-PromptCard([string]$value, [string]$title, [int]$cw, [int]$ch) {
    $c = New-Object System.Windows.Forms.Panel
    $c.Size = New-Object System.Drawing.Size($cw, $ch)
    $c.BackColor = $cCard; $c.Cursor = 'Hand'
    $st = @{ sel = $false }
    $lb = New-Label $title $fSmallB $cText; $lb.Location = New-Object System.Drawing.Point(10, 6); $lb.Cursor = 'Hand'
    $pb = New-Object System.Windows.Forms.PictureBox
    $pb.Image = Get-PromptImage $value; $pb.SizeMode = 'Zoom'; $pb.BackColor = [System.Drawing.Color]::Transparent
    $pb.Size = New-Object System.Drawing.Size(($cw - 16), ($ch - 34)); $pb.Location = New-Object System.Drawing.Point(8, 28); $pb.Cursor = 'Hand'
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
# Xbox / PC picture cards + Hide console window. Used on the PLAY tab (compact) and on the SYSTEM tab (bigger).
function New-PromptsBlock($parent, [int]$cw, [int]$ch) {
    $byId = @{}; foreach ($o in $Model.options) { $byId[$o.id] = $o }
    $lblP = New-Label 'ON-SCREEN BUTTONS' $fCap $cGrey; $parent.Controls.Add($lblP)
    $ptip = 'Choose the button prompts shown in the game: Xbox controller buttons (default) or PC keyboard and mouse icons. The PC icons need a one-time preparation done automatically at start (takes a moment, needs the game on an NTFS drive). No FPS effect.'
    if ($byId.ContainsKey('prompts') -and $byId['prompts'].help -ne '') { $ptip = $byId['prompts'].help }
    $ptip += "`r`n`r`nVariable: USAR_ICONES_PC (0 = Xbox, 1 = PC)"
    $infoP = New-Info $ptip; $parent.Controls.Add($infoP)
    $cx = New-PromptCard 'xbox' 'Xbox buttons' $cw $ch
    $cp = New-PromptCard 'pc' 'PC keyboard icons' $cw $ch
    $parent.Controls.Add($cx); $parent.Controls.Add($cp)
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
        $parent.Controls.Add($chk)
        $htip = $byId['hide_console'].help
        if ($htip -eq '') { $htip = 'Hidden: silent start, progress and errors go to logs\ultimo.log. Reopen settings with Freak-Settings.cmd.' }
        $chkInfo = New-Info ($htip + "`r`n`r`nVariable: HIDE_CONSOLE")
        $parent.Controls.Add($chkInfo)
    }
    return @{ title = $lblP; info = $infoP; cx = $cx; cp = $cp; chk = $chk; chkInfo = $chkInfo }
}

$script:ToolLayout = {
    param($c, $w)
    $t = $c.Tag
    $c.Width = $w
    $t.btn.Location = New-Object System.Drawing.Point(14, 12)
    $t.info.Location = New-Object System.Drawing.Point(($t.btn.Right + 8), 22)
    $t.cap.MaximumSize = New-Object System.Drawing.Size([math]::Max(120, ($w - $t.btn.Right - 60)), 0)
    $t.cap.Location = New-Object System.Drawing.Point(($t.info.Right + 12), (31 - [int]($t.cap.Height / 2)))
    $c.Height = [math]::Max(62, ($t.cap.Bottom + 12))
}
function New-ToolCard($btn, [string]$infoText, $cap) {
    $card = New-Object FreakPanel
    $card.Alpha = 192; $card.BackColor = $cPanel; $card.Height = 62; $card.Width = 900
    $card.Margin = New-Object System.Windows.Forms.Padding(0, 0, 0, 6)
    $btn.Size = New-Object System.Drawing.Size(220, 38)
    $inf = New-Info $infoText
    $card.Controls.Add($btn); $card.Controls.Add($inf); $card.Controls.Add($cap)
    $card.Tag = @{ layout = $script:ToolLayout; btn = $btn; info = $inf; cap = $cap }
    return $card
}
function New-InfoCard([string]$title, [string]$tip) {
    $card = New-Object FreakPanel
    $card.Alpha = 192; $card.BackColor = $cPanel; $card.Height = 200; $card.Width = 900
    $card.Margin = New-Object System.Windows.Forms.Padding(0, 0, 0, 6)
    $t = New-Label $title $fBold $cText; $t.Location = New-Object System.Drawing.Point(14, 8); $card.Controls.Add($t)
    $i = New-Info $tip; $i.Location = New-Object System.Drawing.Point(($t.Right + 6), 10); $card.Controls.Add($i)
    return $card
}
# SYSTEM tab: Xbox / PC buttons + Hide console (the same two choices as at the bottom of PLAY)
function New-InterfaceCard {
    $card = New-InfoCard 'Interface' 'On-screen button icons and the console window. The same two choices are at the bottom of the PLAY tab; changing one here changes it there too.'
    $blk = New-PromptsBlock $card 260 118
    $blk.title.Location = New-Object System.Drawing.Point(14, 36)
    $blk.info.Location = New-Object System.Drawing.Point(($blk.title.Right + 6), 36)
    $blk.cx.Location = New-Object System.Drawing.Point(14, 58); $blk.cp.Location = New-Object System.Drawing.Point(286, 58)
    if ($blk.chk) {
        $blk.chk.Location = New-Object System.Drawing.Point(14, 186)
        $blk.chkInfo.Location = New-Object System.Drawing.Point(($blk.chk.Left + $blk.chk.PreferredSize.Width + 6), 189)
    }
    $card.Height = 224
    $card.Tag = @{ layout = ({ param($c, $w) $c.Width = $w }) }
    return $card
}
# heading of a "rows" group: the group's label (small caps, accent colour) + its info button
function New-Heading($g) {
    $p = New-Object FreakPanel
    $p.Alpha = 215; $p.BackColor = $cBg; $p.Height = 30; $p.Width = 900
    $p.Margin = New-Object System.Windows.Forms.Padding(0, 8, 0, 4)
    $t = New-Label $g.label.ToUpperInvariant() $fSmallB $cTag
    $t.Location = New-Object System.Drawing.Point(12, 6); $p.Controls.Add($t)
    if ($g.help -ne '') { $i = New-Info $g.help; $i.Location = New-Object System.Drawing.Point(($t.Right + 8), 5); $p.Controls.Add($i) }
    $p.Tag = @{ layout = ({ param($c, $w) $c.Width = $w }) }
    return $p
}
# the plain rows of every "rows" group of a tab (heading + one row per option); $slot: 'any' | 'top' | 'rest'
function Add-RowsGroups($fl, [string]$tabId, [string]$slot) {
    foreach ($g in $Model.groups) {
        if (-not $g.rows) { continue }
        if ((Get-GroupNav $g) -ne $tabId) { continue }
        if ($slot -eq 'top' -and $g.slot -ne 'top') { continue }
        if ($slot -eq 'rest' -and $g.slot -eq 'top') { continue }
        $mine = @($g.all | Where-Object { $_.kind -ne 'special' -and (Get-OptNav $_) -eq $tabId })
        if ($mine.Count -eq 0) { continue }
        $fl.Controls.Add((New-Heading $g))
        foreach ($o in $mine) { $fl.Controls.Add((New-Row $o $false)) }
    }
}
function Show-Simulator {
    if (Test-Path -LiteralPath $SimPath) {
        try {
            $psi = New-Object System.Diagnostics.ProcessStartInfo($SimPath); $psi.UseShellExecute = $true
            [void][System.Diagnostics.Process]::Start($psi)
        } catch { [void][System.Windows.Forms.MessageBox]::Show("Could not open the simulator:`r`n" + $_.Exception.Message, $AppTitle) }
    } else { [void][System.Windows.Forms.MessageBox]::Show("Simulator not found:`r`n" + $SimPath, $AppTitle, 'OK', 'Warning') }
}
function Open-Folder([string]$path) {
    if (-not (Test-Path -LiteralPath $path)) { try { [void](New-Item -ItemType Directory -Force -Path $path) } catch { } }
    if ($env:FREAK_UI_NOOPEN) { Write-DetectLog ('folder=noopen ' + $path); return }
    try { [void][System.Diagnostics.Process]::Start('explorer.exe', '"' + $path + '"') }
    catch { [void][System.Windows.Forms.MessageBox]::Show("Could not open the folder:`r`n" + $_.Exception.Message, $AppTitle, 'OK', 'Warning') }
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
            elseif ($tg -is [hashtable] -and $tg.ContainsKey('layout')) { & $tg.layout $c $w }
            else { $c.Width = $w }
        }
        $f.ResumeLayout($true)
    }.GetNewClosure())
    $f.add_Resize($fit)
    $f.Tag = $fit
    return $f
}

# ----- in-game menu (F1) sync marks, Use window values, the F1 MENU tab and the KEY BINDINGS dialog
$script:MarkLabels = New-Object System.Collections.ArrayList
$script:SyncPaused = $false
$script:InDialog = $false
$script:BtnReset = $null
function New-MarkLabel([string[]]$ids) {
    $l = New-Label 'from in-game menu' $fSmallB $cAmber
    $l.Margin = New-Object System.Windows.Forms.Padding(8, 6, 0, 0); $l.Visible = $false
    [void]$script:MarkLabels.Add(@{ ctl = $l; ids = $ids })
    return $l
}
function Update-MenuMarks {
    foreach ($m in $script:MarkLabels) {
        $hit = @($m.ids | Where-Object { $script:FromMenu.ContainsKey($_) })
        if ($hit.Count -gt 0) {
            $e = $script:FromMenu[$hit[0]]
            $m.ctl.Visible = $true
            $tips.SetToolTip($m.ctl, "The game's F1 menu saved " + $e.why + ".`r`nThe game will use it, so this window shows it. Before, this window had: '" + $e.was + "'.`r`nPress PLAY to keep it, or use 'Use window values' on the PLAY tab to put it back.")
        } else { $m.ctl.Visible = $false }
    }
    if ($script:BtnReset) { $script:BtnReset.Text = 'RESET IN-GAME OVERRIDES (' + (Get-MenuOverrideCount) + ' SAVED)' }
    foreach ($f in @($flows.Values)) { if ($f.Tag -is [scriptblock]) { try { & $f.Tag } catch { } } }
}
function Refresh-AfterMenuChange {
    Push-All
    $script:CurPreset = Resolve-CurrentPreset $Model
    Refresh-PresetUi
    Update-MenuOverrides
}
function Invoke-UseWindowValues {
    if ($script:FromMenu.Count -eq 0) { return }
    $ans = 'yes'
    if ($env:FREAK_UI_USEWIN) { $ans = $env:FREAK_UI_USEWIN.ToLowerInvariant() }
    else { $ans = $(if ([System.Windows.Forms.MessageBox]::Show($form, ("$($script:FromMenu.Count) value(s) were taken from the game's F1 menu.`r`n`r`nPut them back to what this window had saved? When you press PLAY, the window values are written to the game's menu file (the old file is kept as menu-settings.<seconds>.bak)."), $AppTitle, 'YesNo', 'Question') -eq 'Yes') { 'yes' } else { 'no' }) }
    if ($ans -eq 'yes') { Revert-MenuMarks; Refresh-AfterMenuChange }
}
function Invoke-ResetInGame {
    $n = Get-MenuOverrideCount
    $ans = 'yes'
    if ($env:FREAK_UI_USEWIN) { $ans = $env:FREAK_UI_USEWIN.ToLowerInvariant() }
    else { $ans = $(if ([System.Windows.Forms.MessageBox]::Show($form, ("RESET IN-GAME OVERRIDES: move the game's menu file aside ($n setting(s); archived next to it as menu-settings.<seconds>.bak, nothing is deleted) and put the rows taken from it back to what this window had saved?`r`n`r`nPLAY writes the window values to a new menu file."), $AppTitle, 'YesNo', 'Question') -eq 'Yes') { 'yes' } else { 'no' }) }
    if ($ans -ne 'yes') { return }
    try { [void](Clear-MenuOverrides) } catch { [void][System.Windows.Forms.MessageBox]::Show("Could not archive the in-game menu file:`r`n" + $_.Exception.Message, $AppTitle, 'OK', 'Warning') }
    Revert-MenuMarks
    Refresh-AfterMenuChange
}
# the file changed (the game's F1 menu saved something): show the new values
function Sync-FromMenuFile {
    if ($script:SyncPaused -or $script:InDialog -or -not $script:Ready) { return }
    $n = 0
    try { $n = Import-MenuSettings $true } catch { }
    if ($n -gt 0) { Refresh-AfterMenuChange }
}

# closures (GetNewClosure) do not see $script: variables: they use these
function Get-OptVal([string]$id) { return [string]$script:Vals[$id] }
function Get-IsBusy { return [bool]$script:Busy }
function Set-IsBusy([bool]$b) { $script:Busy = $b }
function Remove-MenuMark([string]$id) { if ($script:FromMenu.ContainsKey($id)) { $script:FromMenu.Remove($id) } }
function Set-MouseSens([double]$v) { $script:Mouse.Sens = $v; Update-MouseSummary }

# note panel (title + wrapped text) at the top of a tab
function New-NotePanel([string]$title, [string]$text) {
    $card = New-Object FreakPanel
    $card.Alpha = 192; $card.BackColor = $cPanel; $card.Height = 80; $card.Width = 900
    $card.Margin = New-Object System.Windows.Forms.Padding(0, 0, 0, 6)
    $t = New-Label $title $fBold $cText; $t.Location = New-Object System.Drawing.Point(14, 8); $card.Controls.Add($t)
    $b = New-Label $text $fSmall $cGrey; $b.Location = New-Object System.Drawing.Point(14, 32); $card.Controls.Add($b)
    $card.Tag = @{ layout = ({ param($c, $w) $c.Width = $w; $bb = $c.Controls[1]; $bb.MaximumSize = New-Object System.Drawing.Size(($w - 28), 0); $c.Height = $bb.Bottom + 10 }) }
    return $card
}
# one line of the F1 menu: its label and its values exactly as the game's menu has them; changing it changes the same options as everywhere else
function New-MenuRow($mr) {
    $row = New-Object FreakPanel
    $row.Alpha = 192; $row.BackColor = $cPanel; $row.Height = 38; $row.Width = 900
    $row.Margin = New-Object System.Windows.Forms.Padding(0, 0, 0, 6)
    $lbl = New-Label $mr.label $fBold $cText
    $row.Controls.Add($lbl)
    $varsTxt = ''
    if ($mr.vars.Count -gt 0) { $varsTxt = ($mr.vars -join ', ') } else { $varsTxt = '(none: this line of the game''s menu is listed grey)' }
    $info = New-Info ($mr.tip + "`r`n`r`nVariable(s) in menu-settings.txt: " + $varsTxt + "`r`nWindow option(s): " + ($mr.options -join ', '))
    $row.Controls.Add($info)
    $right = New-Object System.Windows.Forms.FlowLayoutPanel
    $right.FlowDirection = 'LeftToRight'; $right.WrapContents = $true; $right.AutoSize = $true; $right.BackColor = [System.Drawing.Color]::Transparent
    $row.Controls.Add($right)
    $nl = $null
    if ($mr.gray) {
        $lbl.ForeColor = (C '#9b94a8')
        Add-Tag $right 'NOT IMPLEMENTED' $cAmber
        foreach ($tc in @($row, $lbl, $right)) { $tips.SetToolTip($tc, $mr.tip) }
        $row.Tag = @{ lbl = $lbl; nl = $null; right = $right; info = $info; opt = $null }
        return $row
    }
    $cmb = New-Object System.Windows.Forms.ComboBox
    $cmb.DropDownStyle = 'DropDownList'; $cmb.Width = 250; $cmb.BackColor = $cCard; $cmb.ForeColor = $cText; $cmb.FlatStyle = 'Flat'
    foreach ($c in $mr.choices) { [void]$cmb.Items.Add($c.label) }
    $right.Controls.Add($cmb)
    if ($mr.live) { Add-Tag $right 'LIVE' $cTag }
    $right.Controls.Add((New-MarkLabel $mr.options))
    if ($mr.only -ne '') { $nl = New-Label '' $fSmallB $cAmber; $row.Controls.Add($nl) }
    $refresh = ({
        $was = Get-IsBusy; Set-IsBusy $true
        try {
            $idx = -1
            for ($i = 0; $i -lt $mr.choices.Count; $i++) {
                $ok = $true
                foreach ($oid in $mr.choices[$i].set.Keys) { if (-not (ValEq (Get-OptVal $oid) $mr.choices[$i].set[$oid])) { $ok = $false; break } }
                if ($ok) { $idx = $i; break }
            }
            if ($cmb.Items.Count -gt $mr.choices.Count) { $cmb.Items.RemoveAt($cmb.Items.Count - 1) }
            if ($idx -ge 0) { $cmb.SelectedIndex = $idx }
            else {   # a value none of the menu's values has: shown as the game's menu shows it (the value itself, or NOT SET / OTHER)
                $mv = Get-MenuValues
                $vals = @($mr.vars | ForEach-Object { [string]$mv[$_] })
                $txt = 'OTHER'
                if (@($vals | Where-Object { $_ -ne '' }).Count -eq 0) { $txt = 'NOT SET' } elseif ($vals.Count -eq 1) { $txt = $vals[0].ToUpperInvariant() }
                [void]$cmb.Items.Add($txt); $cmb.SelectedIndex = $cmb.Items.Count - 1
            }
            if ($mr.only -ne '') {
                $en = ((Get-OptVal 'console_profile') -eq $mr.only)
                $right.Enabled = $en
                $lbl.ForeColor = $(if ($en) { $cText } else { (C '#9b94a8') })
                if ($en) { $nl.Text = '' } else { $nl.Text = 'ONLY WITH ' + $mr.only.ToUpperInvariant().Replace('-', ' ') + ' (see CONSOLE)' }
            }
        } finally { Set-IsBusy $was }
    }.GetNewClosure())
    $cmb.add_SelectedIndexChanged(({
        if (Get-IsBusy) { return }
        $i = $cmb.SelectedIndex
        if ($i -lt 0 -or $i -ge $mr.choices.Count) { return }
        $c = $mr.choices[$i]
        foreach ($oid in $c.set.Keys) { Set-Val $oid $c.set[$oid]; Remove-MenuMark $oid }
        Mark-Custom
        Update-MenuOverrides
    }.GetNewClosure()))
    foreach ($oid in $mr.options) { Add-Setter $oid ({ param($v) & $refresh }.GetNewClosure()) }
    if ($mr.only -ne '') { Add-Setter 'console_profile' ({ param($v) & $refresh }.GetNewClosure()) }
    $row.Tag = @{ lbl = $lbl; nl = $nl; right = $right; info = $info; opt = $null }
    return $row
}
function Build-MenuTab($fl) {
    $fl.Controls.Add((New-NotePanel 'IN-GAME MENU (F1)' 'The same lines, labels and values as the F1 menu in the game, in the same order. The game and this window show the same 21 settings: PLAY writes them to the game''s menu file, and what you change in the F1 menu during the game shows here the next time this window opens (or when it gets focus again). Rows marked "LIVE" also change at once in the game.'))
    foreach ($mr in $Model.menu.rows) { $fl.Controls.Add((New-MenuRow $mr)) }
    $bk = New-Object RoundBtn; $bk.Text = 'KEY BINDINGS (MOUSE AND KEYBOARD)'; $bk.BackColor = $cAccent; $bk.ForeColor = [System.Drawing.Color]::White; $bk.Font = $fBold
    $bk.add_Click({ Show-BindingsDialog })
    $ck = New-ToolCard $bk 'The keys and mouse buttons of the stand-in pad (WASD, mouse as the right stick...), the same list as KEY BINDINGS in the game''s F1 menu. Click Change on a line, then press the key or click the mouse button to use. Saved to input.ini at once.' (New-Label 'Edits input.ini (the game reads it when it opens).' $fSmall $cGrey)
    $bk.Width = 340
    $fl.Controls.Add($ck)
    $br = New-Object RoundBtn; $br.Text = 'RESET IN-GAME OVERRIDES (0 SAVED)'; $br.BackColor = $cCard; $br.ForeColor = $cText; $br.Font = $fBold; $br.Border = $cLine
    $br.add_Click({ Invoke-ResetInGame })
    $script:BtnReset = $br
    $cr = New-ToolCard $br 'Moves the game''s menu file (menu-settings.txt) aside as menu-settings.<seconds>.bak (nothing is deleted) and puts the rows that came from the game''s menu back to what this window had saved. PLAY writes a new menu file from the window values.' (New-Label 'Same line as in the game''s F1 menu.' $fSmall $cGrey)
    $br.Width = 340
    $fl.Controls.Add($cr)
    Update-MenuMarks
}

# ----- KEY BINDINGS dialog (input.ini, the same names and list as the game's F1 menu)
function Get-KeyName([System.Windows.Forms.Keys]$k) {
    $kc = $k -band [System.Windows.Forms.Keys]::KeyCode
    $s = $kc.ToString()
    if ($s -match '^[A-Z]$') { return $s }
    if ($s -match '^D([0-9])$') { return $Matches[1] }
    switch ($s) {
        'Back' { return 'Backspace' } 'Tab' { return 'Tab' } 'Return' { return 'Enter' } 'ShiftKey' { return 'Shift' } 'ControlKey' { return 'Ctrl' } 'Menu' { return 'Alt' }
        'LShiftKey' { return 'LShift' } 'RShiftKey' { return 'RShift' } 'LControlKey' { return 'LCtrl' } 'RControlKey' { return 'RCtrl' } 'LMenu' { return 'LAlt' } 'RMenu' { return 'RAlt' }
        'Capital' { return 'Caps' } 'Space' { return 'Space' } 'Prior' { return 'PageUp' } 'Next' { return 'PageDown' } 'End' { return 'End' } 'Home' { return 'Home' }
        'Left' { return 'Left' } 'Up' { return 'Up' } 'Right' { return 'Right' } 'Down' { return 'Down' } 'Insert' { return 'Insert' } 'Delete' { return 'Delete' }
    }
    if ($s -match '^F([2-9]|1[0-2])$') { return $s }
    return $null
}
function Read-IniValue([string[]]$lines, [string]$name) {
    $v = ''
    foreach ($l in $lines) {
        $t = ($l -split '[#;]')[0]
        $i = $t.IndexOf('=')
        if ($i -gt 0 -and $t.Substring(0, $i).Trim() -ieq $name) { $v = $t.Substring($i + 1).Trim() }
    }
    return $v
}
function Set-IniValue([string]$name, [string]$value) {
    $dir = Split-Path -Parent $InputIni
    if (-not (Test-Path -LiteralPath $dir)) { [void](New-Item -ItemType Directory -Force -Path $dir) }
    $lines = @()
    if (Test-Path -LiteralPath $InputIni) { $lines = [System.IO.File]::ReadAllLines($InputIni) }
    else { $def = Join-Path $ConfigDir 'input.default.ini'; if (Test-Path -LiteralPath $def) { $lines = [System.IO.File]::ReadAllLines($def) } }
    $out = New-Object System.Collections.ArrayList; $done = $false
    foreach ($l in $lines) {
        $t = ($l -split '[#;]')[0]; $i = $t.IndexOf('=')
        if ($i -gt 0 -and $t.Substring(0, $i).Trim() -ieq $name) { if (-not $done) { [void]$out.Add("$name = $value"); $done = $true }; continue }
        [void]$out.Add($l)
    }
    if (-not $done) { [void]$out.Add("$name = $value") }
    [System.IO.File]::WriteAllText($InputIni, (($out -join "`r`n") + "`r`n"), (New-Object System.Text.UTF8Encoding($false)))
}
function Show-BindingsDialog {
    $script:InDialog = $true
    $d = New-Object System.Windows.Forms.Form
    $d.Text = 'KEY BINDINGS (MOUSE AND KEYBOARD)'; $d.StartPosition = 'CenterParent'; $d.FormBorderStyle = 'FixedDialog'
    $d.MaximizeBox = $false; $d.MinimizeBox = $false; $d.ShowInTaskbar = $false; $d.KeyPreview = $true
    $d.AutoScaleDimensions = New-Object System.Drawing.SizeF(96, 96); $d.AutoScaleMode = 'Dpi'
    $d.ClientSize = New-Object System.Drawing.Size(640, 640); $d.BackColor = $cBg; $d.ForeColor = $cText; $d.Font = $fUi
    $t = New-Label 'KEY BINDINGS (MOUSE AND KEYBOARD)' $fBig $cText; $t.Location = New-Object System.Drawing.Point(18, 10); $d.Controls.Add($t)
    $sub = New-Label 'The keys of the stand-in pad, as in the F1 menu of the game. Press Change on a line, then the key or mouse button to use (Esc cancels). Saved to input.ini at once.' $fSmall $cGrey
    $sub.MaximumSize = New-Object System.Drawing.Size(600, 0); $sub.Location = New-Object System.Drawing.Point(20, 42); $d.Controls.Add($sub)
    $lines = @(); if (Test-Path -LiteralPath $InputIni) { $lines = [System.IO.File]::ReadAllLines($InputIni) }
    $pn = New-Object System.Windows.Forms.Panel
    $pn.AutoScroll = $true; $pn.Location = New-Object System.Drawing.Point(14, 84); $pn.Size = New-Object System.Drawing.Size(612, 474); $pn.BackColor = $cPanel
    $d.Controls.Add($pn)
    $st = @{ waiting = $null }
    $status = New-Label '' $fBold $cAmber; $status.Location = New-Object System.Drawing.Point(18, 566); $status.MaximumSize = New-Object System.Drawing.Size(600, 0); $d.Controls.Add($status)
    $banner = New-Object System.Windows.Forms.Label
    $banner.Text = 'PRESS A KEY, OR CLICK HERE WITH THE MOUSE BUTTON TO USE (ESC CANCELS)'; $banner.TextAlign = 'MiddleCenter'; $banner.Font = $fBold
    $banner.BackColor = $cAccent; $banner.ForeColor = [System.Drawing.Color]::White; $banner.Size = New-Object System.Drawing.Size(612, 44); $banner.Location = New-Object System.Drawing.Point(14, 40); $banner.Visible = $false
    $d.Controls.Add($banner); $banner.BringToFront()
    $y = 6
    foreach ($bd in $Model.menu.bindings) {
        $name = $bd.name; $shown = (Read-IniValue $lines $name).ToUpperInvariant(); if ($shown -eq '') { $shown = $bd.def }
        $l = New-Label $bd.label $fUi $cText; $l.Location = New-Object System.Drawing.Point(12, ($y + 6)); $pn.Controls.Add($l)
        if ($name -eq 'MouseSensitivity') {
            $nu = New-Object System.Windows.Forms.NumericUpDown
            $nu.DecimalPlaces = 1; $nu.Minimum = [decimal]0.1; $nu.Maximum = [decimal]5.0; $nu.Increment = [decimal]0.1; $nu.Width = 80
            $nu.BackColor = $cCard; $nu.ForeColor = $cText; $nu.Location = New-Object System.Drawing.Point(300, ($y + 3))
            $sv = 1.0; [void][double]::TryParse($shown, [System.Globalization.NumberStyles]::Float, $Inv, [ref]$sv)
            if ($sv -lt 0.1) { $sv = 0.1 }; if ($sv -gt 5.0) { $sv = 5.0 }
            $nu.Value = [decimal]$sv
            $nu.add_ValueChanged(({
                try { $val = Fmt ([double]$nu.Value) 1; Set-IniValue 'MouseSensitivity' $val; Set-MouseSens ([double]$nu.Value); $status.ForeColor = $cGreen; $status.Text = 'MOUSE SENSITIVITY: ' + $val + ' (saved)' }
                catch { $status.ForeColor = $cAmber; $status.Text = 'COULD NOT SAVE INPUT.INI' }
            }.GetNewClosure()))
            $pn.Controls.Add($nu)
        }
        else {
            $kl = New-Label $shown $fBold $cTag; $kl.Location = New-Object System.Drawing.Point(300, ($y + 6)); $pn.Controls.Add($kl)
            $bt = New-Object RoundBtn; $bt.Text = 'Change'; $bt.Size = New-Object System.Drawing.Size(90, 28); $bt.Location = New-Object System.Drawing.Point(490, ($y + 2))
            $bt.BackColor = $cCard; $bt.ForeColor = $cText; $bt.Border = $cLine; $bt.Font = $fSmallB
            $nm = $name; $lb = $bd.label
            $bt.add_Click(({ $st.waiting = @{ name = $nm; label = $lb; ctl = $kl }; $banner.Visible = $true; $status.Text = 'PRESS A KEY OR MOUSE BUTTON: ' + $lb; $status.ForeColor = $cAmber; $d.Focus() }.GetNewClosure()))
            $pn.Controls.Add($bt)
        }
        $y += 34
    }
    $apply = ({
        param([string]$keyName)
        $w = $st.waiting; if (-not $w) { return }
        $st.waiting = $null; $banner.Visible = $false
        try { Set-IniValue $w.name $keyName; $w.ctl.Text = $keyName.ToUpperInvariant(); $status.ForeColor = $cGreen; $status.Text = $w.label + ': ' + $keyName.ToUpperInvariant() + ' (saved to input.ini)' }
        catch { $status.ForeColor = $cAmber; $status.Text = 'COULD NOT SAVE INPUT.INI' }
    }.GetNewClosure())
    $d.add_KeyDown(({
        param($s, $e)
        if (-not $st.waiting) { return }
        $e.Handled = $true; $e.SuppressKeyPress = $true
        if ($e.KeyCode -eq 'Escape') { $st.waiting = $null; $banner.Visible = $false; $status.Text = ''; return }
        $n = Get-KeyName $e.KeyData
        if (-not $n) { $status.ForeColor = $cAmber; $status.Text = 'THAT KEY HAS NO NAME IN INPUT.INI: TRY ANOTHER'; return }
        & $apply $n
    }.GetNewClosure()))
    $banner.add_MouseDown(({
        param($s, $e)
        $n = switch ($e.Button.ToString()) { 'Left' { 'LMB' } 'Right' { 'RMB' } 'Middle' { 'MMB' } 'XButton1' { 'Mouse4' } 'XButton2' { 'Mouse5' } default { $null } }
        if ($n) { & $apply $n }
    }.GetNewClosure()))
    $ok = New-Object System.Windows.Forms.Button
    $ok.Text = 'Close'; $ok.Size = New-Object System.Drawing.Size(110, 36); $ok.Location = New-Object System.Drawing.Point(516, 596)
    Style-Button $ok $cGreen ([System.Drawing.Color]::White); $ok.DialogResult = 'OK'; $d.Controls.Add($ok)
    if ($env:FREAK_UI_BINDINGS) {   # dev hook: screenshot, no blocking window (a key name as the value assigns that key to MOVE FORWARD first)
        $d.Show($form); [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 300; [System.Windows.Forms.Application]::DoEvents()
        if ($env:FREAK_UI_BINDINGS -ne '1') { $st.waiting = @{ name = 'LeftUp'; label = 'MOVE FORWARD'; ctl = (New-Label '' $fUi $cText) }; & $apply $env:FREAK_UI_BINDINGS }
        $bmp = New-Object System.Drawing.Bitmap($d.Width, $d.Height)
        $d.DrawToBitmap($bmp, (New-Object System.Drawing.Rectangle(0, 0, $d.Width, $d.Height)))
        if ($env:FREAK_UI_SHOT) { $bmp.Save((Join-Path $env:FREAK_UI_SHOT 'bindings-dialog.png'), [System.Drawing.Imaging.ImageFormat]::Png) }
        $bmp.Dispose(); $d.Hide(); $d.Dispose(); $script:InDialog = $false; return
    }
    [void]$d.ShowDialog($form)
    $d.Dispose()
    $script:InDialog = $false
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

# ----- readiness: the two things Play-Freak.cmd needs (runtime binary + the game next to the freakshow folder)
function Get-ReadyProblems {
    $p = @()
    $exe = Join-Path (Join-Path $Root 'bin') 'freak-play.exe'
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { $p += 'bin\freak-play.exe is missing (build it with tools\Build-Native.cmd).' }
    $gameDir = Split-Path -Parent $Root
    if (-not $gameDir -or -not (Test-Path -LiteralPath (Join-Path $gameDir 'game_scarlett_master.exe') -PathType Leaf)) { $p += 'The game was not found: game_scarlett_master.exe must be in the folder that contains the freakshow folder.' }
    return $p
}

# ----- top bar: FREAKSHOW + tabs
$script:DetectBusy = $false
$navBar = New-Object FreakPanel
$navBar.Dock = 'Top'; $navBar.Height = 58; $navBar.GradA0 = 228; $navBar.GradA1 = 150; $navBar.GradA2 = 0; $navBar.GradPos = 0.62
$lblBrand = New-Label 'FREAKSHOW' $fBrand ([System.Drawing.Color]::White)
$lblBrand.Location = New-Object System.Drawing.Point(22, 13); $navBar.Controls.Add($lblBrand)
$lblRight = New-Label 'GTA VI launcher' $fSmall (C '#d9d2e4'); $lblRight.Anchor = 'Top,Right'
$navBar.Controls.Add($lblRight)
$placeNav = {
    $lblRight.Location = New-Object System.Drawing.Point(($navBar.ClientSize.Width - $lblRight.Width - 20), 22)
    $lastR = 0; foreach ($t in $script:TabButtons) { if ($t.Right -gt $lastR) { $lastR = $t.Right } }
    $lblRight.Visible = ($lblRight.Left -gt ($lastR + 12))
}
$navBar.add_Resize($placeNav)

$tabHost = New-Glass 0
$tabHost.Dock = 'Fill'
$form.Controls.Add($tabHost); $form.Controls.Add($navBar)
$tabHost.BringToFront()
$script:TabPages = New-Object System.Collections.ArrayList
$script:TabButtons = New-Object System.Collections.ArrayList
$script:TabIds = New-Object System.Collections.ArrayList
$script:TabBuilt = @{}
$script:Play = @{}
$presetButtons = @{}
$navIds = @($Model.nav | ForEach-Object { $_.id })
function Get-GroupNav($g) { if ($navIds -contains $g.nav -and $g.nav -ne 'play') { return $g.nav } else { return 'performance' } }
function Get-OptNav($o) {
    if ($o.nav -ne '' -and $navIds -contains $o.nav) { return $o.nav }
    $g = $script:GroupById[$o.group]
    if ($g) { return (Get-GroupNav $g) }
    return 'performance'
}

function Select-Tab([int]$i) {
    for ($k = 0; $k -lt $script:TabPages.Count; $k++) {
        $script:TabPages[$k].Visible = ($k -eq $i)
        $script:TabButtons[$k].Active = ($k -eq $i); $script:TabButtons[$k].Invalidate()
    }
    Ensure-Tab $i
    if ($script:TabIds[$i] -eq 'play') { Layout-Play $true }
}
function Select-TabById([string]$id) { $i = $script:TabIds.IndexOf($id); if ($i -ge 0) { Select-Tab $i } }

# ----- detect + map buttons (placed on the TOOLS tab; created now so the dev hooks and the icon timer always have them)
$btnDetect = New-Object RoundBtn
$btnDetect.Text = 'Detect my PC'; $btnDetect.BackColor = $cAccent; $btnDetect.ForeColor = [System.Drawing.Color]::White; $btnDetect.Font = $fBold
$detTip = 'Reads your CPU, GPU, VRAM, RAM and game disk (read-only: it only reads system information, changes nothing and sends nothing). Then it shows the recommended preset and settings and asks Apply / Cancel. Xbox/PC buttons, console, mouse aiming and Skip frames are never changed.'
if (Test-Path -LiteralPath (Get-DetectorPath) -PathType Leaf) { $btnDetect.add_Click({ Invoke-DetectPc }) }
else { $btnDetect.Enabled = $false; $detTip = 'Not available: tools\Detect-Hardware.ps1 was not found, so this button is disabled. ' + $detTip }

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
    $old = $btnMap.Icon; $btnMap.Icon = $img; $btnMap.Invalidate(); if ($old) { $old.Dispose() }
    $script:MapIconStamp = $stamp
}
$btnMap = New-Object RoundBtn
$btnMap.Text = 'Interactive map'; $btnMap.BackColor = $cCard; $btnMap.ForeColor = $cText; $btnMap.Font = $fBold; $btnMap.Border = $cLine
$btnMap.add_Click({
    if ($env:FREAK_UI_NOOPEN) { Write-DetectLog ('map=noopen ' + $MapUrl); return }
    try {
        $psi = New-Object System.Diagnostics.ProcessStartInfo($MapUrl); $psi.UseShellExecute = $true
        [void][System.Diagnostics.Process]::Start($psi)
    } catch { [void][System.Windows.Forms.MessageBox]::Show("Could not open the browser:`r`n" + $_.Exception.Message, $AppTitle, 'OK', 'Warning') }
})
Update-MapIcon
$script:mapTimer = New-Object System.Windows.Forms.Timer; $script:mapTimer.Interval = 2000
$script:mapTimer.add_Tick({ try { Update-MapIcon } catch { } })
$script:mapTimer.Start()

# ----- PLAY tab: preset strip, summary chips, PLAY / CANCEL + status, Xbox/PC + Hide console + "don't show again"
$script:Chips = @()
function Update-Chips {
    if (-not $script:Chips -or $script:Chips.Count -eq 0) { return }
    $byId = @{}; foreach ($o in $Model.options) { $byId[$o.id] = $o }
    foreach ($ch in $script:Chips) {
        $def = $ch.def; $pill = $ch.ctl
        $o = $byId[$def.option]
        $v = [string]$script:Vals[$def.option]
        if ($def.hide -contains $v) { $pill.Visible = $false; continue }
        $lab = $v
        if ($def.labels.ContainsKey($v)) { $lab = $def.labels[$v] }
        else { foreach ($x in $o.values) { if ($x.value -eq $v) { $lab = $x.label } } }
        if ($v -eq '' -and -not $def.labels.ContainsKey($v)) { $lab = 'DEFAULT' }
        $txt = $def.text.Replace('{value}', $v).Replace('{label}', $lab).ToUpperInvariant()
        if ($pill.Text -ne $txt) { $pill.Text = $txt; $pill.FitWidth() }
        $pill.Visible = $true
    }
    if ($script:Play.dock) { Layout-Play $true }
}
function Layout-Play([bool]$force) {
    $d = $script:Play
    if (-not $d.dock) { return }
    $dock = $d.dock
    $W = $d.page.ClientSize.Width; $PH = $d.page.ClientSize.Height
    if ($W -lt 200) { return }
    if (-not $force -and $d.lastW -eq $W -and $d.lastH -eq $PH) { return }
    $d.lastW = $W; $d.lastH = $PH
    if ($dock.Width -ne $W) { $dock.Width = $W }
    $padX = 26; $rightW = 316
    $leftW = $W - $rightW - ($padX * 3)
    if ($leftW -lt 380) { $leftW = 380 }
    $rx = $W - $padX - $rightW
    $y0 = 38
    $d.lblPreset.Location = New-Object System.Drawing.Point($padX, $y0)
    $y = $y0 + $d.lblPreset.Height + 4
    # six buttons (VERY LOW, LOW, MEDIUM, HIGH, VERY HIGH, CUSTOM): each as wide as its text needs; a second row when they do not fit
    $maxRow = $leftW - 30
    $x = $padX; $ry0 = $y; $lastB = $null
    foreach ($b in $d.presetOrder) {
        $bw = [System.Windows.Forms.TextRenderer]::MeasureText($b.Text, $b.Font).Width + 22
        if ($bw -lt 64) { $bw = 64 }
        if (($x + $bw) -gt ($padX + $maxRow) -and $x -gt $padX) { $x = $padX; $y += 40 }
        $b.Size = New-Object System.Drawing.Size($bw, 36); $b.Location = New-Object System.Drawing.Point($x, $y); $x += $bw + 4; $lastB = $b
    }
    $d.presetInfo.Location = New-Object System.Drawing.Point(($x + 4), ($y + 9))
    $y += 36 + 10
    $cx = $padX; $cy = $y
    foreach ($ch in $script:Chips) {
        $p = $ch.ctl
        if (-not $p.Visible) { continue }
        if (($cx + $p.Width) -gt ($padX + $leftW) -and $cx -gt $padX) { $cx = $padX; $cy += 32 }
        $p.Location = New-Object System.Drawing.Point($cx, $cy); $cx += $p.Width + 6
    }
    $y = $cy + 26 + 14
    $d.btnPlay.Size = New-Object System.Drawing.Size(190, 52); $d.btnPlay.Location = New-Object System.Drawing.Point($padX, $y)
    $d.btnCancel.Size = New-Object System.Drawing.Size(104, 40); $d.btnCancel.Location = New-Object System.Drawing.Point(($padX + 200), ($y + 6))
    $d.lblStatus.Location = New-Object System.Drawing.Point(($padX + 316), ($y + 26 - [int]($d.lblStatus.Height / 2)))
    $y += 52 + 8
    $d.lblSentence.MaximumSize = New-Object System.Drawing.Size($leftW, 0)
    $d.lblSentence.Location = New-Object System.Drawing.Point($padX, $y)
    $sh = $d.lblSentence.GetPreferredSize((New-Object System.Drawing.Size($leftW, 0))).Height
    $y += $sh + 14
    # right column
    $ry = $y0
    $pb = $d.prompts
    $pb.title.Location = New-Object System.Drawing.Point($rx, $ry)
    $pb.info.Location = New-Object System.Drawing.Point(($pb.title.Right + 6), ($ry - 2))
    $ry += $pb.title.Height + 6
    $cw = [int](($rightW - 8) / 2)
    $pb.cx.Location = New-Object System.Drawing.Point($rx, $ry); $pb.cp.Location = New-Object System.Drawing.Point(($rx + $cw + 8), $ry)
    $ry += $pb.cx.Height + 8
    if ($pb.chk) {
        $pb.chk.Location = New-Object System.Drawing.Point($rx, $ry)
        $pb.chkInfo.Location = New-Object System.Drawing.Point(($pb.chk.Left + $pb.chk.PreferredSize.Width + 6), ($ry + 3))
        $ry += 26
    }
    $d.chkNo.Location = New-Object System.Drawing.Point($rx, $ry)
    $d.infoNo.Location = New-Object System.Drawing.Point(($d.chkNo.Left + $d.chkNo.PreferredSize.Width + 6), ($ry + 3))
    $ry += 26 + 8
    if ($d.lblOv) {
        $d.lblOv.MaximumSize = New-Object System.Drawing.Size(($rightW - 28), 0)
        $d.lblOv.Location = New-Object System.Drawing.Point($rx, $ry)
        $d.infoOv.Location = New-Object System.Drawing.Point(($rx + $rightW - 22), $ry)
        $ry += $d.lblOv.GetPreferredSize((New-Object System.Drawing.Size(($rightW - 28), 0))).Height + 4
        if ($d.btnClearOv.Visible) {
            $d.btnClearOv.Size = New-Object System.Drawing.Size($rightW, 30); $d.btnClearOv.Location = New-Object System.Drawing.Point($rx, $ry)
            $ry += 30 + 4
        }
    }
    $ry += 8
    $h = [math]::Max($y, $ry)
    $dock.SetBounds(0, ($PH - $h), $W, $h)
}
function Update-Ready {
    $d = $script:Play
    if (-not $d.dock) { return }
    $pr = Get-ReadyProblems
    if ($pr.Count -eq 0) {
        $d.lblStatus.Text = 'Ready'; $d.lblStatus.ForeColor = [System.Drawing.Color]::White
        $d.lblSentence.Text = 'Everything Freakshow needs is in place.'; $d.lblSentence.ForeColor = (C '#e6e0ee')
    } else {
        $d.lblStatus.Text = 'Not ready'; $d.lblStatus.ForeColor = $cRed
        $d.lblSentence.Text = ($pr -join ' '); $d.lblSentence.ForeColor = $cRed
    }
}
function Build-PlayPage($pg) {
    $d = $script:Play
    $dock = New-Object FreakPanel
    $dock.Dock = 'None'; $dock.Height = 250; $dock.Anchor = 'Top,Left'
    $d.page = $pg
    $dock.GradA0 = 0; $dock.GradA1 = 150; $dock.GradA2 = 232; $dock.GradPos = 0.2
    $pg.Controls.Add($dock)
    $d.dock = $dock
    $d.lblPreset = New-Label 'PRESET' $fCap (C '#e6e0ee'); $dock.Controls.Add($d.lblPreset)
    $d.presetOrder = @()
    $tipsTxt = @()
    foreach ($p in $Model.presets) {
        $b = New-Object RoundBtn
        $b.Text = $p.short; $b.Font = $fBold; $b.Radius = 7
        $presetId = $p.id
        $b.add_Click(({
            Apply-Preset $Model $presetId
            $script:GroupSel = @{}
            Push-All
            Refresh-PresetUi
            Update-MenuOverrides
        }.GetNewClosure()))
        $dock.Controls.Add($b); $presetButtons[$p.id] = $b; $d.presetOrder += $b
        $tipsTxt += ($p.short + ' = ' + $p.label + ': ' + $p.help)
    }
    $bc = New-Object RoundBtn
    $bc.Text = 'CUSTOM'; $bc.Font = $fBold; $bc.Radius = 7
    $bc.add_Click({ Select-TabById 'graphics' })
    $dock.Controls.Add($bc); $presetButtons['custom'] = $bc; $d.presetOrder += $bc
    $d.presetInfo = New-Info (($tipsTxt -join "`r`n`r`n") + "`r`n`r`nCUSTOM = your own mix: it lights up when the settings no longer match a preset (click it to open GRAPHICS). A preset sets every basic option that has a preset value; groups and options can be changed afterwards.")
    $dock.Controls.Add($d.presetInfo)
    # summary chips (data driven: options.json summary_chips)
    $byId = @{}; foreach ($o in $Model.options) { $byId[$o.id] = $o }
    foreach ($def in $Model.chips) {
        if (-not $byId.ContainsKey($def.option)) { continue }
        $pill = New-Object Pill
        if ($def.tip -ne '') { $tips.SetToolTip($pill, $def.tip) }
        $dock.Controls.Add($pill)
        $script:Chips += , @{ def = $def; ctl = $pill }
    }
    # PLAY / CANCEL
    $btnPlay = New-Object RoundBtn
    $btnPlay.Text = 'PLAY'; $btnPlay.Gradient = $true; $btnPlay.Radius = 9; $btnPlay.ForeColor = (C '#1c0a14'); $btnPlay.Font = $fPlay
    $btnCancel = New-Object RoundBtn
    $btnCancel.Text = 'CANCEL'; $btnCancel.BackColor = [System.Drawing.Color]::FromArgb(200, 24, 18, 34); $btnCancel.ForeColor = $cText; $btnCancel.Font = $fBold; $btnCancel.Border = (C '#7a6c8a')
    $d.lblStatus = New-Label 'Ready' $fStatus ([System.Drawing.Color]::White)
    $d.lblSentence = New-Label '' $fSmall (C '#e6e0ee')
    $dock.Controls.Add($btnPlay); $dock.Controls.Add($btnCancel); $dock.Controls.Add($d.lblStatus); $dock.Controls.Add($d.lblSentence)
    $d.btnPlay = $btnPlay; $d.btnCancel = $btnCancel
    Set-Variable -Name btnPlay -Value $btnPlay -Scope Script
    Set-Variable -Name btnCancel -Value $btnCancel -Scope Script
    # right column: Xbox / PC + Hide console + don't show again
    $d.prompts = New-PromptsBlock $dock 154 92
    $chkNo = New-Object System.Windows.Forms.CheckBox
    $chkNo.Text = "Don't show this screen again"; $chkNo.AutoSize = $true; $chkNo.Font = $fBold; $chkNo.ForeColor = $cText
    $chkNo.BackColor = [System.Drawing.Color]::Transparent; $chkNo.Checked = ($script:ShowOnStart -eq '0')
    $dock.Controls.Add($chkNo)
    $infoNo = New-Info 'When ticked, the game starts straight away next time (a 3-second countdown lets you press C to open this screen). You can always reopen the settings by pressing C during the countdown or running Freak-Settings.cmd. Tick it once the game runs well for you.'
    $dock.Controls.Add($infoNo)
    $d.chkNo = $chkNo; $d.infoNo = $infoNo
    # In-game menu overrides: what the F1 menu in the game saved wins over this screen (see launcher\CONTRACT.md). PLAY keeps them; the button archives the file.
    $d.lblOv = New-Label '' $fSmall (C '#e6e0ee'); $dock.Controls.Add($d.lblOv)
    $d.infoOv = New-Info "The game's F1 menu and this window are two views of the same 21 settings. The game saves its choices in menu-settings.txt (in %LOCALAPPDATA%\VIctory) and applies that file OVER launcher-env.cmd at every start. This window reads the file when it opens (and when it gets focus again) and shows the values the game will use; rows taken from the game's menu are marked 'from in-game menu'. When you press PLAY, all 21 settings are written to the file (the old file is kept as menu-settings.<seconds>.bak), so the F1 menu shows exactly what this window shows. 'Use window values' puts the marked rows back to what this window had saved."
    $dock.Controls.Add($d.infoOv)
    $btnClearOv = New-Object RoundBtn
    $btnClearOv.Text = 'Use window values'; $btnClearOv.Font = $fBold; $btnClearOv.Radius = 7
    $btnClearOv.BackColor = [System.Drawing.Color]::FromArgb(200, 24, 18, 34); $btnClearOv.ForeColor = $cText; $btnClearOv.Border = (C '#7a6c8a')
    $dock.Controls.Add($btnClearOv)
    $d.btnClearOv = $btnClearOv
    $btnClearOv.add_Click({
        Invoke-UseWindowValues
    })
    Set-Variable -Name chkNo -Value $chkNo -Scope Script
    $btnCancel.add_Click({ $script:ExitCode = 2; $form.Close() })
    $btnPlay.add_Click({
        try {
            if ($script:Play.chkNo.Checked) { $script:ShowOnStart = '0' } else { $script:ShowOnStart = '1' }
            $script:CurPreset = Resolve-CurrentPreset $Model
            Save-State $Model
            Save-Env $Model
            try { [void](Save-MenuSettings) } catch { [void][System.Windows.Forms.MessageBox]::Show("Could not write the in-game menu file (" + $MenuSettings + "):`r`n" + $_.Exception.Message, $AppTitle, 'OK', 'Warning') }
            try { Save-InputIni } catch { [void][System.Windows.Forms.MessageBox]::Show("Could not save the mouse settings (input.ini):`r`n" + $_.Exception.Message, $AppTitle, 'OK', 'Warning') }
            if ($env:FREAK_UI_NOWARM -eq '1' -or -not (Get-Command Start-WarmView -ErrorAction SilentlyContinue)) {
                $script:ExitCode = 0
                $form.Close()
            } else {
                # PLAY keeps the window open and ALWAYS shows the "Preparing shaders" view (progress, Skip warm-up, Cancel; a complete cache shows "Shaders ready" at once;
                # with the warm-up switched off it says so and goes on); exit 10 when it is time to start the game
                $script:SyncPaused = $true
                Start-WarmView $form $Root { param($c) $script:ExitCode = $c; $form.Close() } -Disabled:($script:Vals['warm_up'] -eq '0')
            }
        } catch {
            [void][System.Windows.Forms.MessageBox]::Show("Could not save the settings:`r`n" + $_.Exception.Message, $AppTitle, 'OK', 'Error')
        }
    })
    $pg.add_Resize({ Layout-Play $false })
    Update-Ready
    Update-Chips
    Update-MenuOverrides
    Layout-Play $true
}

# ----- lazily built tabs: GRAPHICS / PERFORMANCE / SYSTEM / TOOLS (groups by nav) and ALL OPTIONS (every option, search)
function Ensure-Tab([int]$i) {
    $id = $script:TabIds[$i]
    if ($script:TabBuilt.ContainsKey($id)) { return }
    $script:TabBuilt[$id] = $true
    if ($id -eq 'play') { return }
    $fl = $flows[$id]
    if (-not $fl) { return }
    $old = $form.Cursor; $form.Cursor = [System.Windows.Forms.Cursors]::WaitCursor
    if ($id -eq 'menu') { Build-MenuTab $fl }
    elseif ($id -eq 'all') {
        foreach ($g in $Model.groups) {
            foreach ($o in $g.all) {
                if ($o.kind -eq 'special' -or $o.id -eq 'mouse_config') { continue }
                $r = New-Row $o $true
                $fl.Controls.Add($r)
                [void]$script:AdvRows.Add($r)
            }
        }
    }
    else {
        if ($id -eq 'tools') {
            $fl.Controls.Add((New-ToolCard $btnDetect $detTip (New-Label 'Reads your hardware and recommends a preset. Nothing changes until you press Apply.' $fSmall $cGrey)))
            $fl.Controls.Add((New-ToolCard $btnMap 'Opens the GTA VI interactive map in your web browser (gtabase.com). Needs internet.' (New-Label 'Opens the interactive map in your browser.' $fSmall $cGrey)))
            $bs = New-Object RoundBtn; $bs.Text = 'Mouse simulator'; $bs.BackColor = $cCard; $bs.ForeColor = $cText; $bs.Font = $fBold; $bs.Border = $cLine
            $bs.add_Click({ Show-Simulator })
            $fl.Controls.Add((New-ToolCard $bs 'Opens a small 3D scene in your browser that runs the same formula as the emulator, so you can feel the mouse aiming settings before playing.' (New-Label 'Try the mouse aiming feel in a 3D scene (browser).' $fSmall $cGrey)))
            $bl = New-Object RoundBtn; $bl.Text = 'Open logs folder'; $bl.BackColor = $cCard; $bl.ForeColor = $cText; $bl.Font = $fBold; $bl.Border = $cLine
            $bl.add_Click({ Open-Folder (Join-Path $Root 'logs') })
            $fl.Controls.Add((New-ToolCard $bl 'Opens the logs folder (ultimo.log has the progress and errors of the last start).' (New-Label 'Where ultimo.log and the other logs are written.' $fSmall $cGrey)))
            $bf = New-Object RoundBtn; $bf.Text = 'Open Freakshow folder'; $bf.BackColor = $cCard; $bf.ForeColor = $cText; $bf.Font = $fBold; $bf.Border = $cLine
            $bf.add_Click({ Open-Folder $Root })
            $fl.Controls.Add((New-ToolCard $bf 'Opens the folder that holds Play-Freak.cmd, the launcher, config and logs.' (New-Label 'The folder this launcher runs from.' $fSmall $cGrey)))
        }
        if ($id -eq 'system') {
            Add-RowsGroups $fl $id 'top'
            $fl.Controls.Add((New-InterfaceCard))
            Add-RowsGroups $fl $id 'rest'
            $bm = New-Object RoundBtn; $bm.Text = 'Mouse aiming...'; $bm.BackColor = $cAccent; $bm.ForeColor = [System.Drawing.Color]::White; $bm.Font = $fBold
            $bm.add_Click({ Show-MouseDialog })
            Update-MouseSummary
            $fl.Controls.Add((New-ToolCard $bm 'Opens the mouse aiming window: the mouse moves the game''s right stick (camera). Set sensitivity, camera boost, deadzone, invert Y, enable it and choose the on/off key, with a 3D simulator that uses the same formula as the emulator. Use Save settings there to write input.ini.' $lblMouseSummary))
        }
        if ($id -ne 'system' -and $id -ne 'tools') { Add-RowsGroups $fl $id 'any' }
        # inline-group options (plain rows) that belong to this tab
        foreach ($g in $Model.groups) {
            if (-not $g.inline) { continue }
            foreach ($o in $g.all) {
                if ($o.kind -eq 'special' -or $o.id -eq 'hide_console' -or $o.id -eq 'prompts') { continue }
                if ((Get-OptNav $o) -ne $id) { continue }
                $fl.Controls.Add((New-Row $o $false))
            }
        }
        foreach ($g in $Model.groups) {
            if ($g.inline -or $g.rows -or $g.opts.Count -eq 0) { continue }
            if ((Get-GroupNav $g) -ne $id) { continue }
            $fl.Controls.Add((New-GroupCard $g))
        }
    }
    $fl.ResumeLayout($true)
    & $fl.Tag
    Push-All
    $form.Cursor = $old
}
$flows = @{}
foreach ($nv in $Model.nav) {
    $id = $nv.id
    $pg = New-Glass 0
    $pg.Dock = 'Fill'; $pg.Visible = $false
    $tb = New-Object NavTab
    $tb.Text = $nv.label; $tb.Height = 40; $tb.FitWidth()
    $tabIndex = $script:TabButtons.Count
    $tb.add_Click(({ Select-Tab $tabIndex }.GetNewClosure()))
    $navBar.Controls.Add($tb); [void]$script:TabButtons.Add($tb)
    if ($id -eq 'play') { Build-PlayPage $pg }
    else { $fl = New-Flow; $pg.Controls.Add($fl); $flows[$id] = $fl }
    $tabHost.Controls.Add($pg); [void]$script:TabPages.Add($pg); [void]$script:TabIds.Add($id)
}
# ALL OPTIONS (search)
$pgAll = New-Glass 0
$pgAll.Dock = 'Fill'; $pgAll.Visible = $false
$tbAll = New-Object NavTab
$tbAll.Text = 'ALL OPTIONS'; $tbAll.Height = 40; $tbAll.FitWidth()
$allIndex = $script:TabButtons.Count
$tbAll.add_Click(({ Select-Tab $allIndex }.GetNewClosure()))
$navBar.Controls.Add($tbAll); [void]$script:TabButtons.Add($tbAll)
$topAll = New-Glass 150
$topAll.Dock = 'Top'; $topAll.Height = 48
$sl = New-Label 'Search:' $fBold $cText; $sl.Location = New-Object System.Drawing.Point(14, 14); $topAll.Controls.Add($sl)
$search = New-Object System.Windows.Forms.TextBox
$search.Location = New-Object System.Drawing.Point(80, 11); $search.Width = 320; $search.BackColor = $cCard; $search.ForeColor = $cText; $search.BorderStyle = 'FixedSingle'
$topAll.Controls.Add($search)
$rb = New-Object RoundBtn
$rb.Text = 'Reset to defaults'; $rb.Size = New-Object System.Drawing.Size(150, 30); $rb.Location = New-Object System.Drawing.Point(420, 9); $rb.BackColor = $cCard; $rb.ForeColor = $cText; $rb.Border = $cLine
$topAll.Controls.Add($rb)
$flAll = New-Flow
$pgAll.Controls.Add($flAll); $pgAll.Controls.Add($topAll); $flAll.BringToFront()
$flows['all'] = $flAll
$search.add_TextChanged(({
    $q = $search.Text.Trim().ToLowerInvariant()
    $flAll.SuspendLayout()
    foreach ($r in $script:AdvRows) {
        $o = $r.Tag.opt
        $gl = ''
        if ($script:GroupById.ContainsKey($o.group)) { $gl = $script:GroupById[$o.group].label.ToLowerInvariant() }
        $r.Visible = ($q -eq '' -or $o.label.ToLowerInvariant().Contains($q) -or $o.name.ToLowerInvariant().Contains($q) -or $o.id.ToLowerInvariant().Contains($q) -or $gl.Contains($q))
    }
    $flAll.ResumeLayout()
}.GetNewClosure()))
$rb.add_Click({
    $a = [System.Windows.Forms.MessageBox]::Show('Reset ALL options to their defaults?', $AppTitle, 'YesNo', 'Question')
    if ($a -eq 'Yes') { Reset-Defaults $Model; $script:GroupSel = @{}; Push-All; Mark-Custom }
})
$tabHost.Controls.Add($pgAll); [void]$script:TabPages.Add($pgAll); [void]$script:TabIds.Add('all')

# tab buttons laid out after the brand
$tx = $lblBrand.Right + 24
foreach ($tb in $script:TabButtons) { $tb.Location = New-Object System.Drawing.Point($tx, 10); $tx += $tb.Width + 2 }
& $placeNav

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
# PLAY tab check for the dev dump: every control of the bottom block must lie inside the window and the two columns must not overlap
function Test-PlayLayout {
    $d = $script:Play
    $bad = @()
    $cr = $form.ClientRectangle
    foreach ($c in $d.dock.Controls) {
        if (-not $c.Visible) { continue }
        $r = $form.RectangleToClient($d.dock.RectangleToScreen($c.Bounds))
        if (-not $cr.Contains($r)) { $bad += ('' + $c.GetType().Name + ':' + $c.Text) }
    }
    $left = 0; $right = 99999
    foreach ($c in @($d.btnPlay, $d.btnCancel, $d.lblStatus, $d.lblSentence)) { if ($c.Right -gt $left) { $left = $c.Right } }
    foreach ($b in $d.presetOrder) { if ($b.Right -gt $left) { $left = $b.Right } }
    foreach ($ch in $script:Chips) { if ($ch.ctl.Visible -and $ch.ctl.Right -gt $left) { $left = $ch.ctl.Right } }
    $left = [math]::Max($left, $d.presetInfo.Right)
    foreach ($c in @($d.prompts.title, $d.prompts.cx, $d.chkNo)) { if ($c.Left -lt $right) { $right = $c.Left } }
    $ov = ($left -gt $right)
    $art = $form.ClientSize.Height - $navBar.Height - $d.dock.Height
    return ('outside=[{0}] columnsOverlap={1} dockH={2} dockTop={4} pageH={5} artH={3}' -f ($bad -join ','), $ov, $d.dock.Height, $art, $d.dock.Top, $d.dock.Parent.Height)
}
$form.add_Shown({
    $form.Activate()
    $script:Ready = $true
    # the game's F1 menu may save while this window is open (Freak-Settings.cmd): look at the file now and then, and when the window gets focus
    $script:SyncTimer = New-Object System.Windows.Forms.Timer; $script:SyncTimer.Interval = 1500
    $script:SyncTimer.add_Tick({ try { if (-not $script:SyncPaused -and -not $script:InDialog -and (Get-MenuFileStamp) -ne $script:MenuStamp) { Sync-FromMenuFile } } catch { } })
    $script:SyncTimer.Start()
    $form.add_Activated({ try { if (-not $script:SyncPaused -and -not $script:InDialog -and (Get-MenuFileStamp) -ne $script:MenuStamp) { Sync-FromMenuFile } } catch { } })
    if ($env:FREAK_UI_PRESET) {   # dev hook: pick a preset like clicking its button (very_low|low|medium|high|very_high, old names work)
        $hp = Resolve-PresetId $env:FREAK_UI_PRESET
        if (@($Model.presets | Where-Object { $_.id -eq $hp }).Count -gt 0) { Apply-Preset $Model $hp; $script:GroupSel = @{}; Push-All; Refresh-PresetUi; Update-MenuOverrides }
    }
    $script:ShownMs = $script:SW.ElapsedMilliseconds
    if ($env:FREAK_UI_TIMING) { [System.IO.File]::WriteAllText($env:FREAK_UI_TIMING, "shown_ms=$($script:ShownMs)`r`n") }
    if ($env:FREAK_UI_SHOT -or $env:FREAK_UI_DUMP -or $env:FREAK_UI_AUTOPLAY -or $env:FREAK_UI_DETECT -or $env:FREAK_UI_MOUSE -or $env:FREAK_UI_BINDINGS) {   # dev self-test hooks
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
                        Select-Tab 0
                        for ($n = 0; $n -lt 2; $n++) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 60 }
                        if ($env:FREAK_UI_SHOT) { Save-Shot ('size-{0}x{1}' -f $form.ClientSize.Width, $form.ClientSize.Height) }
                        $lines += ("client={0}x{1} play={2} cancel={3} playVisible={4} {5}" -f $form.ClientSize.Width, $form.ClientSize.Height, $btnPlay.Bounds, $btnCancel.Bounds, $btnPlay.Visible, (Test-PlayLayout))
                    }
                    [System.IO.File]::WriteAllText($env:FREAK_UI_DUMP, (($lines -join "`r`n") + "`r`n"))
                    $form.WindowState = 'Normal'; $form.ClientSize = New-Object System.Drawing.Size(980, 720)
                }
                if ($env:FREAK_UI_SIZE -match '^(\d+)x(\d+)$') {   # dev hook: window client size WxH before the shots
                    $form.WindowState = 'Normal'; $form.ClientSize = New-Object System.Drawing.Size([int]$Matches[1], [int]$Matches[2])
                    for ($n = 0; $n -lt 4; $n++) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 80 }
                }
                if ($env:FREAK_UI_MENU_TOUCH) {   # dev hook: "KEY=value,KEY=value" is written into the menu file as the game's F1 menu would, then the window reloads it
                    $ents = Get-MenuFileEntries
                    foreach ($pair in $env:FREAK_UI_MENU_TOUCH.Split(',')) { $i = $pair.IndexOf('='); if ($i -gt 0) { $ents[$pair.Substring(0, $i)] = $pair.Substring($i + 1) } }
                    [System.IO.File]::WriteAllText($MenuSettings, ((@($ents.Keys | ForEach-Object { $_ + '=' + $ents[$_] }) -join "`r`n") + "`r`n"), [System.Text.Encoding]::ASCII)
                    Sync-FromMenuFile
                    [System.Windows.Forms.Application]::DoEvents()
                }
                if ($env:FREAK_UI_MODE) {   # dev hook: "group=mode,group=mode" (like clicking the master buttons)
                    foreach ($pair in $env:FREAK_UI_MODE.Split(',')) { $kv = $pair.Split('='); if ($kv.Count -eq 2) { Apply-GroupMode $kv[0] $kv[1] } }
                    [System.Windows.Forms.Application]::DoEvents()
                }
                if ($env:FREAK_UI_MOUSE) { Show-MouseDialog }
                if ($env:FREAK_UI_BINDINGS) { Show-BindingsDialog }
                if ($env:FREAK_UI_DETECT) { Invoke-DetectPc; [System.Windows.Forms.Application]::DoEvents() }   # dev hook: apply|cancel, no blocking dialog
                if ($env:FREAK_UI_SHOT) {
                    for ($i = 0; $i -lt $script:TabPages.Count; $i++) {
                        Select-Tab $i; [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 300; [System.Windows.Forms.Application]::DoEvents()
                        Save-Shot ("tab$i")
                    }
                    # the group's Details open (FREAK_UI_OPEN = group id, default cpu), on the tab that holds it
                    $og = $env:FREAK_UI_OPEN; if (-not $og) { $og = 'cpu' }
                    if ($script:GroupById.ContainsKey($og)) { Select-TabById (Get-GroupNav $script:GroupById[$og]) } else { Select-Tab 0 }
                    Set-GroupOpen $og $true
                    [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 300; [System.Windows.Forms.Application]::DoEvents()
                    Save-Shot 'tab0-details'
                    Select-Tab 0
                    if ($env:FREAK_UI_WARM_FAKE) { Start-WarmView $form $Root { param($c) $script:ExitCode = $c; $form.Close() } }
                    else { $script:ExitCode = 2; $form.Close() }
                }
                if ($env:FREAK_UI_AUTOPLAY -eq 'play') { $btnPlay.PerformClick() }
                elseif ($env:FREAK_UI_AUTOPLAY -eq 'cancel') { $btnCancel.PerformClick() }
                elseif ($env:FREAK_UI_DUMP -or $env:FREAK_UI_DETECT -or $env:FREAK_UI_MOUSE -or $env:FREAK_UI_BINDINGS) { $script:ExitCode = 2; $form.Close() }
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
