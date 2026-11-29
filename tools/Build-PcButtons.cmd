@echo off
rem ============================================================================
rem Build-PcButtons.cmd - builds the "PC button prompts" game folder (mirror).
rem
rem Result: ROOT\pc-buttons\mirror\ = the game folder as hardlinks/junctions (no 150 GB copy,
rem same NTFS volume as the game) where ONLY data.rpf (keyboard/mouse icons) and
rem data\ttdb\ui\platform.ttpf are replaced. Your original game files are never modified.
rem
rem The modified data.rpf is game data, so it is NOT shipped. It is generated from YOUR own
rem data.rpf with the iconicpink-blue mod tools (preferred: ROOT\iconicpink-blue; fallback:
rem pc-buttons\mod; plain Python 3, takes minutes) and cached in pc-buttons\out\ (with
rem out\data.rpf.src = which game file it was made from).
rem If the freakshow folder (or the game) was moved, junctions in the mirror that point to the old
rem place are detected and re-pointed (links only; game files and pc-buttons\out are never touched).
rem Safe to run again and safe to interrupt: it only fills in what is missing, and the marker
rem file mirror\.ready is written LAST. Nothing is downloaded and nothing of the game is deleted.
rem
rem Usage: Build-PcButtons.cmd [-DryRun]     (or FREAK_DRYRUN=1) = check everything, write nothing.
rem Needs: NTFS (or ReFS) game drive, ~3 GB free, Python 3.8+ only the first time.
rem Python: PATH (python / py), or set FREAK_PYTHON=C:\path\to\python.exe
rem Log: logs\pc-buttons.log. With the hidden console (FREAK_HIDDEN=1) progress/errors are shown as
rem   short pop-up windows (they close by themselves, they never block the game).
rem Exit code: 0 = mirror ready (or dry run), 1 = failed (caller falls back to Xbox prompts).
rem Test switch: FREAK_PB_SIMULATE=nopython,nontfs,crossdrive,lowspace,nolink,nojunction,badhash
rem ============================================================================
set "PB_ROOT=%~dp0.."
set "PB_SELF=%~f0"
if /i "%~1"=="-DryRun" set "PB_DRYRUN=1"
if "%FREAK_DRYRUN%"=="1" set "PB_DRYRUN=1"
powershell -NoProfile -ExecutionPolicy Bypass -Command "$t=[IO.File]::ReadAllText($env:PB_SELF); $i=$t.LastIndexOf('#'+'PS-BEGIN'); Invoke-Expression $t.Substring($i)"
exit /b %errorlevel%

#PS-BEGIN
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $env:PB_ROOT).Path.TrimEnd('\')
$game = (Resolve-Path -LiteralPath (Join-Path $root '..')).Path.TrimEnd('\')
$pb = Join-Path $root 'pc-buttons'
$mirror = Join-Path $pb 'mirror'
$out = Join-Path $pb 'out'
$ready = Join-Path $mirror '.ready'
$mark = '.pasta_espelho_iconicpink'
$dry = ($env:PB_DRYRUN -eq '1')
$hidden = ($env:FREAK_HIDDEN -eq '1')
$sim = @(([string]$env:FREAK_PB_SIMULATE) -split '[,; ]+' | Where-Object { $_ })
$logDir = Join-Path $root 'logs'
$logFile = Join-Path $logDir 'pc-buttons.log'
# data.rpf the mod was written and tested against (other versions are tried but with a warning)
$testedSha = @('E5AF629EF458BB7BE55CAE3DC890C69613C8028060AC765D54A4CCD73991640C')

function LogOnly($m) {
    if ($dry) { return }
    try {
        if (-not (Test-Path -LiteralPath $logDir)) { New-Item -ItemType Directory -Force -Path $logDir | Out-Null }
        Add-Content -LiteralPath $logFile -Value ('{0} {1}' -f (Get-Date -Format 'HH:mm:ss'), $m) -Encoding ASCII
    } catch { }
}
function Say($m, $color) {
    if ($color) { Write-Host $m -ForegroundColor $color } else { Write-Host $m }
    LogOnly $m
}
# Pop-up that closes by itself (WScript Popup timeout) in a separate process: never blocks. Only in hidden mode.
function Notify($text, $secs, $icon) {
    if (-not $hidden -or $dry) { return }
    try {
        $env:PB_MSG = [string]$text; $env:PB_SECS = [string]$secs; $env:PB_ICO = [string]($icon + 4096)
        $c = '$w=New-Object -ComObject WScript.Shell; [void]$w.Popup($env:PB_MSG,[int]$env:PB_SECS,"Freakshow - PC buttons",[int]$env:PB_ICO)'
        $enc = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($c))
        Start-Process -FilePath 'powershell.exe' -ArgumentList '-NoProfile', '-WindowStyle', 'Hidden', '-EncodedCommand', $enc | Out-Null
    } catch { }
}
function Fail($m) {
    Say ''
    Say ('PC buttons: ' + $m) 'Red'
    Say 'Your original game files were not changed. The game will use the Xbox button prompts.'
    Notify ('PC button icons could not be prepared:' + [Environment]::NewLine + $m + [Environment]::NewLine + [Environment]::NewLine + 'The game starts with Xbox buttons. Details: logs\pc-buttons.log') 60 16
    exit 1
}
function Get-StaleJunctions($mdir, $gdir) {
    # junctions inside the mirror (recursing only into real folders) that do not point to the matching
    # folder of the CURRENT game folder: moved/removed target, or no such folder in the game any more.
    foreach ($i in @(Get-ChildItem -LiteralPath $mdir -Force -ErrorAction SilentlyContinue)) {
        if ($i.Name.StartsWith('.') -or -not $i.PSIsContainer) { continue }
        $g = Join-Path $gdir $i.Name
        if ($i.LinkType -eq 'Junction') {
            $t = [string]@($i.Target)[0]
            $gOk = Test-Path -LiteralPath $g -PathType Container
            $tOk = [bool]$t -and (Test-Path -LiteralPath $t -PathType Container)
            if ((-not $gOk) -or (-not $tOk) -or ($t.TrimEnd('\') -ine $g.TrimEnd('\'))) { $i.FullName }
        } elseif (-not ($i.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            if (Test-Path -LiteralPath $g -PathType Container) { Get-StaleJunctions $i.FullName $g }
        }
    }
}
function Same-File($a, $b) { ($a.Length -eq $b.Length) -and ($a.LastWriteTimeUtc.Ticks -eq $b.LastWriteTimeUtc.Ticks) }
function Remove-LinkOnly($p) {
    # removes ONE file link or ONE junction (never follows a junction, never recursive)
    $i = Get-Item -LiteralPath $p -Force -ErrorAction SilentlyContinue
    if (-not $i) { return }
    if ($i.PSIsContainer) { [IO.Directory]::Delete($p, $false) } else { [IO.File]::Delete($p) }
}

try {
    if ($dry) { Say 'PC buttons: DRY RUN - checking only, nothing is written.' }
    else {
        try { New-Item -ItemType Directory -Force -Path $logDir | Out-Null; Set-Content -LiteralPath $logFile -Value ('Build-PcButtons ' + (Get-Date)) -Encoding ASCII } catch { }
    }
    LogOnly ('game=' + $game + ' root=' + $root)

    # ---- 0. the game folder ----
    if (-not (Test-Path -LiteralPath (Join-Path $game 'game_scarlett_master.exe'))) { Fail 'game_scarlett_master.exe not found in the parent folder. Place the freakshow folder inside the game folder.' }
    if (-not (Test-Path -LiteralPath (Join-Path $game 'data.rpf'))) { Fail 'data.rpf not found in the game folder (is the game complete?).' }
    $orig = Get-Item -LiteralPath (Join-Path $game 'data.rpf')
    $stamp = '{0}|{1}' -f $orig.Length, $orig.LastWriteTimeUtc.Ticks
    $mdata = Join-Path $mirror 'data.rpf'
    $srcTtpf = Join-Path $game 'data\ttdb\ui\platform.ttpf'
    $outRpf = Join-Path $out 'data.rpf'
    $outTtpf = Join-Path $out 'platform.ttpf'
    $meta = Join-Path $out 'data.rpf.src'

    # ---- 1. drive checks: NTFS/ReFS and the same drive (hardlinks cannot cross drives) ----
    if ($game.StartsWith('\\') -or $root.StartsWith('\\')) { Fail 'The game folder is on a network path (\\server\share). Hardlinks need a local NTFS drive.' }
    $gq = [IO.Path]::GetPathRoot($game); $rq = [IO.Path]::GetPathRoot($root)
    $fmt = ''
    try { $fmt = (New-Object IO.DriveInfo($gq)).DriveFormat } catch { $fmt = '?' }
    if ($sim -contains 'nontfs') { $fmt = 'exFAT' }
    if ($fmt -ne 'NTFS' -and $fmt -ne 'ReFS') { Fail ('The game drive ' + $gq + ' is formatted as ' + $fmt + ', not NTFS. The mirror needs hardlinks/junctions (NTFS). Move the game folder (with freakshow inside) to an NTFS drive, or keep the Xbox prompts.') }
    if (($sim -contains 'crossdrive') -or ($gq -ine $rq)) { Fail ('The freakshow folder (' + $rq + ') and the game (' + $gq + ') are on different drives. Hardlinks cannot cross drives: keep freakshow physically inside the game folder.') }
    LogOnly ('filesystem=' + $fmt)

    # ---- 2. already built? (fast path: no hashing, no writes) ----
    $swaps = @{}
    $swaps['data.rpf'] = $outRpf
    if ((Test-Path -LiteralPath $outTtpf) -and (Test-Path -LiteralPath $srcTtpf)) { $swaps['data\ttdb\ui\platform.ttpf'] = $outTtpf }
    $script:missingDirs = @()

    function Test-MirrorReady {
        if (-not (Test-Path -LiteralPath $ready)) { return 'no .ready marker (build did not finish)' }
        $s = ([string](Get-Content -LiteralPath $ready -TotalCount 1)).Trim()
        if ($s -ne $stamp) { return 'the game data.rpf is not the one this mirror was built for' }
        if (-not (Test-Path -LiteralPath $mdata)) { return 'mirror data.rpf is missing' }
        foreach ($k in $swaps.Keys) {
            $mi = Join-Path $mirror $k
            if (-not (Test-Path -LiteralPath $mi)) { return ('mirror file missing: ' + $k) }
            if (-not (Same-File (Get-Item -LiteralPath $mi) (Get-Item -LiteralPath $swaps[$k]))) { return ('mirror file is not the cached modified one: ' + $k) }
        }
        $stale = @(Get-StaleJunctions $mirror $game)
        if ($stale.Count -gt 0) { return ('STALE-LINKS: ' + $stale.Count + ' junction(s) in the mirror point to a moved or missing place (for example ' + $stale[0].Substring($mirror.Length).TrimStart('\') + ')') }
        foreach ($item in Get-ChildItem -LiteralPath $game -Force) {
            if ($item.Name -eq $mark -or $item.Name -eq '.ready' -or $item.Name.StartsWith('.')) { continue }
            $dst = Join-Path $mirror $item.Name
            if ($item.PSIsContainer) {
                if ($item.FullName.TrimEnd('\') -ieq $root) { continue }
                $di = Get-Item -LiteralPath $dst -Force -ErrorAction SilentlyContinue
                if (-not $di) { $script:missingDirs += $item.Name; continue }
                if (-not (Test-Path -LiteralPath $dst)) { return ('broken link in the mirror: ' + $item.Name) }
                if ($di.LinkType -eq 'Junction') {
                    $t = [string]@($di.Target)[0]
                    if ($t -and ($t.TrimEnd('\') -ine $item.FullName.TrimEnd('\'))) { return ('folder ' + $item.Name + ' in the mirror points to another place') }
                }
            } else {
                $fi = Get-Item -LiteralPath $dst -Force -ErrorAction SilentlyContinue
                if (-not $fi) { return ('file missing in the mirror: ' + $item.Name) }
                if (($fi.Length -ne $item.Length) -and (-not $swaps.ContainsKey($item.Name.ToLower()))) { return ('file differs in the mirror: ' + $item.Name) }
            }
        }
        if (-not (Test-Path -LiteralPath (Join-Path $mirror 'game_scarlett_master.exe'))) { return 'mirror is missing game_scarlett_master.exe' }
        return ''
    }
    $why = Test-MirrorReady
    if ($why -like 'STALE-LINKS*') {
        # the folder was moved: re-point ONLY the junctions (a junction is removed as a link, never followed;
        # hardlinks stay valid on the same volume; game files, pc-buttons\out and .ready are not touched)
        $stale = @(Get-StaleJunctions $mirror $game)
        Say ('PC buttons: ' + $stale.Count + ' mirror junction(s) point to a place that moved or no longer exists' + $(if ($dry) { ' (dry run: would re-point them).' } else { ': re-pointing them (links only).' })) 'Yellow'
        if (-not $dry) {
            foreach ($p in $stale) {
                if (-not $p.StartsWith($mirror + '\', [StringComparison]::OrdinalIgnoreCase)) { continue }   # never outside the mirror
                $li = Get-Item -LiteralPath $p -Force -ErrorAction SilentlyContinue
                if (-not $li -or $li.LinkType -ne 'Junction') { continue }
                [IO.Directory]::Delete($p, $false)
                $g = Join-Path $game $p.Substring($mirror.Length + 1)
                if ((Test-Path -LiteralPath $g -PathType Container) -and ($g.TrimEnd('\') -ine $root)) {
                    New-Item -ItemType Junction -Path $p -Target $g | Out-Null
                    LogOnly ('  re-pointed junction: ' + $p + ' -> ' + $g)
                } else { LogOnly ('  removed orphan junction (no such folder in the game): ' + $p) }
            }
            $why = Test-MirrorReady
        } else { Say 'PC buttons: DRY RUN - stopping here (nothing written).'; exit 0 }
    }
    if (-not $why) {
        Say 'PC buttons: mirror already built and up to date (nothing rebuilt).'
        if ($script:missingDirs.Count -gt 0) { Say ('  note: folders of the game folder not present in the mirror (not game data, ignored): ' + ($script:missingDirs -join ', ')) }
        exit 0
    }
    Say ('PC buttons: mirror needs work: ' + $why)

    # ---- 3. can this PC make links? (probe with throw-away links, removed right away; skipped in dry run) ----
    if (-not $dry) {
        New-Item -ItemType Directory -Force -Path $pb | Out-Null
        $pf = Join-Path $pb ('.probe-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
        try {
            if ($sim -contains 'nolink') { throw 'simulated: hardlink not allowed' }
            New-Item -ItemType HardLink -Path ($pf + '.f') -Value $orig.FullName | Out-Null
        } catch {
            Fail ('Cannot create hardlinks to the game files (' + $_.Exception.Message + '). Usual causes: the game folder is read-only or protected (for example WindowsApps / Program Files), or not NTFS. Copy the game to a normal folder you own.')
        } finally { try { Remove-LinkOnly ($pf + '.f') } catch { } }
        try {
            if ($sim -contains 'nojunction') { throw 'simulated: junction not allowed' }
            New-Item -ItemType Junction -Path ($pf + '.j') -Target $game | Out-Null
        } catch {
            Fail ('Cannot create folder junctions (' + $_.Exception.Message + '). Check that you can write to the freakshow folder and that no security software blocks it.')
        } finally { try { Remove-LinkOnly ($pf + '.j') } catch { } }
    }

    # ---- 4. modified data.rpf (cached in pc-buttons\out, tied to YOUR data.rpf by SHA-256) ----
    Say 'PC buttons: checking your data.rpf (SHA-256, a few seconds, reads only)...'
    $sha = (Get-FileHash -LiteralPath $orig.FullName -Algorithm SHA256).Hash
    LogOnly ('data.rpf length=' + $orig.Length + ' sha256=' + $sha)
    if ($testedSha -notcontains $sha) { Say '  note: this data.rpf is a different version than the one the mod was tested with. The build checks it itself and stops if it does not fit.' 'Yellow' }
    $ttpfLen = 0
    if (Test-Path -LiteralPath $srcTtpf) { $ttpfLen = (Get-Item -LiteralPath $srcTtpf).Length }
    $cacheOk = $false
    $legacy = $false
    if ((Test-Path -LiteralPath $outRpf) -and ((Get-Item -LiteralPath $outRpf).Length -eq $orig.Length)) {
        if (Test-Path -LiteralPath $meta) {
            $m = @{}
            foreach ($l in Get-Content -LiteralPath $meta) { $kv = $l -split '=', 2; if ($kv.Count -eq 2) { $m[$kv[0].Trim()] = $kv[1].Trim() } }
            $shaForCheck = $sha
            if ($sim -contains 'badhash') { $shaForCheck = 'SIMULATED' }
            if (($m['srcsha256'] -eq $shaForCheck) -and ($m['srclen'] -eq [string]$orig.Length) -and ($m['ttpfsrclen'] -eq [string]$ttpfLen)) { $cacheOk = $true }
            else { Say '  the cached pc-buttons\out\data.rpf was made from a different game file: it will be regenerated.' 'Yellow' }
        } else {
            # cache from an older version of this script (no .src file): trust it by size once and record it
            $cacheOk = $true; $legacy = $true
            Say '  cached data.rpf has no .src record (older build): accepting it by size and recording the current game hash.' 'Yellow'
        }
    }
    $regen = $false
    if ($cacheOk) {
        Say 'PC buttons: using cached pc-buttons\out\data.rpf'
        if ($legacy -and -not $dry) { Set-Content -LiteralPath $meta -Value @("srclen=$($orig.Length)", "srcsha256=$sha", "outlen=$($orig.Length)", "ttpfsrclen=$ttpfLen") -Encoding ASCII }
    } else {
        $regen = $true
        $expected = @{
            'preparar.py'     = 'DB2EBB8C3582C7DCF363E2BC19B06F600953A6EB269370C0A77122B78F98949C'
            'rpf9_garimpo.py' = 'DE6FE8472B363B028CC5C6EBB02B7E04944180699E7A50E87E9FF13B41D5796D'
            'gfx_svg.py'      = '8C56271A7A1DF2606C32F0F831F6F4CEF4F72C5DA6BC9CAA571E6E3E021822C4'
            'fonte_jogo.py'   = '4558548F8DB505A554F254190CB3B22EBE80DCC6D1FB05410D04AA2734886AD6'
            'teclas_pc.py'    = 'E1CAF7D6A1BACEF52B4130C7D7520456D3527C0937530270CD9F6DB67B4B7925'
            'gfx_build.py'    = 'B6D8195499B53E63B80FC9E8113914CBB458FC1C0C2A8CDF847CA8EADB39E03E'
            'rpf_patch.py'    = 'EB15FAB2CAF13964C9DC4E9CAB87FD1217E619B4075913137EC708E4CFA7EB7C'
            'ttpf_patch.py'   = '5E23B19B2DBB33A87573D63150D27EA26FC0B6F69F9FA3CF02F743050F100FD8'
            'ttpf.py'         = '4FE3A04770B5D428F26E37385F60317B3988B9EBE65FCF71AFA3517FD6AB58BE'
            'detile.py'       = 'A8881557E8DF4C6E4F14CC8BE3BE674CA2E7727E47B9108C34517577353E9582'
        }
        # mod source: the full mod folder ROOT\iconicpink-blue is preferred, pc-buttons\mod is the fallback.
        # A candidate is used only if every expected file is there with the reviewed SHA-256 (the first
        # candidate's problem is reported if none passes). Same tools\*.py names/layout in both.
        $modRoot = $null; $modProblem = $null
        foreach ($cand in @((Join-Path $root 'iconicpink-blue'), (Join-Path $pb 'mod'))) {
            $prob = $null
            if (-not (Test-Path -LiteralPath $cand -PathType Container)) { $prob = 'mod folder not found: ' + $cand.Substring($root.Length + 1); }
            else {
                foreach ($k in $expected.Keys) {
                    $p = Join-Path $cand ('tools\' + $k)
                    if (-not (Test-Path -LiteralPath $p)) { $prob = 'missing mod file ' + $cand.Substring($root.Length + 1) + '\tools\' + $k; break }
                    if ((Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash -ne $expected[$k]) { $prob = 'mod file changed since review: ' + $cand.Substring($root.Length + 1) + '\tools\' + $k + '. Nothing was run.'; break }
                }
            }
            if (-not $prob) { $modRoot = $cand; break }
            if (-not $modProblem) { $modProblem = $prob }
            LogOnly ('mod candidate rejected: ' + $prob)
        }
        if (-not $modRoot) { Fail $modProblem }
        LogOnly ('mod=' + $modRoot)
        $pngOk = $false
        $png = Join-Path $modRoot 'docs\controls.png'
        if ((Test-Path -LiteralPath $png) -and ((Get-FileHash -LiteralPath $png -Algorithm SHA256).Hash -eq 'B35D5B03AEDADB06D6AC3A608EE6D39A921C20CF4BC94223E9D93BDC62CF5CBA')) { $pngOk = $true }

        # -- Python 3 (never downloaded or installed by this script) --
        function Test-Python($exe) {
            $r = 0
            $old = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
            try {
                $o = & $exe -I -c 'import sys,zlib,struct,mmap,hashlib,xml.etree.ElementTree;print(sys.version_info[0]*100+sys.version_info[1])' 2>$null
                if ($LASTEXITCODE -eq 0) { $r = [int]("$o".Trim()) }
            } catch { $r = 0 } finally { $ErrorActionPreference = $old }
            return $r
        }
        $py = $null
        $pyHelp = 'Python 3.8 or newer was not found. Install it from python.org (tick "Add python.exe to PATH"), or point to an existing one by setting the environment variable FREAK_PYTHON to the full path of python.exe, then start the game again. Nothing is downloaded automatically.'
        if ($sim -notcontains 'nopython') {
            if ($env:FREAK_PYTHON) {
                $cand = $env:FREAK_PYTHON.Trim('"')
                if (Test-Path -LiteralPath $cand -PathType Container) { $cand = Join-Path $cand 'python.exe' }
                if (-not (Test-Path -LiteralPath $cand)) { Fail ('FREAK_PYTHON points to a file that does not exist: ' + $cand) }
                $v = Test-Python $cand
                if ($v -lt 308) { Fail ('FREAK_PYTHON is not a working Python 3.8+ (' + $cand + ').') }
                $py = $cand
            } else {
                foreach ($c in 'python', 'python3', 'py') {
                    foreach ($cmd in @(Get-Command $c -All -ErrorAction SilentlyContinue)) {
                        if (-not $cmd.Source) { continue }
                        if ((Test-Python $cmd.Source) -ge 308) { $py = $cmd.Source; break }
                    }
                    if ($py) { break }
                }
            }
        }
        if (-not $py) { Fail $pyHelp }
        LogOnly ('python=' + $py)

        # -- free space on the game drive --
        $free = (New-Object IO.DriveInfo($gq)).AvailableFreeSpace
        if ($sim -contains 'lowspace') { $free = 1GB }
        $need = [math]::Max(3GB, 4 * $orig.Length)
        if ($free -lt $need) { Fail ('Not enough free space on drive ' + $gq + ': ' + [math]::Round($free / 1GB, 1) + ' GB free, about ' + [math]::Round($need / 1GB, 1) + ' GB needed for the one-time build (the extra files are kept in pc-buttons\out).') }

        if ($dry) {
            Say 'PC buttons: DRY RUN - the modified data.rpf would be generated now (python ok, space ok). Stopping.'
            exit 0
        }
        Notify 'First time only: preparing the PC keyboard/mouse button icons from your game files. This takes a few minutes (no download). The game opens afterwards. If it fails, it starts with Xbox buttons.' 25 64
        Say 'PC buttons: generating the keyboard-icon data.rpf from your own game file (a few minutes, reads only)...'
        New-Item -ItemType Directory -Force -Path $out | Out-Null
        $work = Join-Path $out 'work'
        New-Item -ItemType Directory -Force -Path $work | Out-Null
        function Run($label, $argv) {
            Say ('  ' + $label)
            $rc = 1
            $old = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
            try {
                & $py -I -B @argv 2>&1 | ForEach-Object { $s = "$_"; LogOnly ('    ' + $s); if (-not $hidden) { Write-Host ('    ' + $s) } }
                $rc = $LASTEXITCODE
            } finally { $ErrorActionPreference = $old }
            if ($rc -ne 0) { throw ('step failed: ' + $label + ' (see logs\pc-buttons.log). Is your data.rpf a different game version than the mod supports?') }
        }
        Push-Location $modRoot
        try {
            Run '1/5 reading icons and fonts from your data.rpf...' @('tools\preparar.py', (Join-Path $game 'data.rpf'), (Join-Path $work 'game'))
            $env:GTA_FONTES = Join-Path $work 'game\gfxfontlib_efigs.gfx'
            Run '2/5 drawing keyboard icons...' @('tools\teclas_pc.py', (Join-Path $work 'svg'))
            Run '3/5 building the icon file...' @('tools\gfx_build.py', (Join-Path $work 'game\input_icons.gfx'), (Join-Path $work 'svg'), (Join-Path $work 'input_icons_full.gfx'), '--tamanho-original')
            Run '4/5 writing the modified COPY of data.rpf (about 460 MB)...' @('tools\rpf_patch.py', (Join-Path $game 'data.rpf'), (Join-Path $work 'input_icons_full.gfx'), (Join-Path $work 'data.rpf'))
            if ((Test-Path -LiteralPath $srcTtpf) -and $pngOk) {
                Say '  5/5 controller artwork (optional)...'
                $old = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
                try { & $py -I -B tools\ttpf_patch.py $srcTtpf 'docs\controls.png' (Join-Path $work 'platform.ttpf') 2>&1 | ForEach-Object { LogOnly ('    ' + "$_") }; $trc = $LASTEXITCODE } finally { $ErrorActionPreference = $old }
                if ($trc -ne 0) { Say '  (controller artwork skipped; button icons still work)' 'Yellow' }
            }
        } finally { Pop-Location }
        if (-not (Test-Path -LiteralPath (Join-Path $work 'data.rpf'))) { throw 'the build did not produce data.rpf' }
        if ((Get-Item -LiteralPath (Join-Path $work 'data.rpf')).Length -ne $orig.Length) { throw 'generated data.rpf has an unexpected size; aborting (the cache was not touched).' }
        # publish into the cache: ttpf first, data.rpf, and the .src record LAST (a cache without it is never trusted)
        if (Test-Path -LiteralPath $meta) { Remove-Item -LiteralPath $meta -Force }
        if (Test-Path -LiteralPath (Join-Path $work 'platform.ttpf')) { Move-Item -LiteralPath (Join-Path $work 'platform.ttpf') $outTtpf -Force }
        elseif (Test-Path -LiteralPath $outTtpf) { Remove-Item -LiteralPath $outTtpf -Force }
        Move-Item -LiteralPath (Join-Path $work 'data.rpf') $outRpf -Force
        Set-Content -LiteralPath $meta -Value @("srclen=$($orig.Length)", "srcsha256=$sha", "outlen=$($orig.Length)", "ttpfsrclen=$ttpfLen") -Encoding ASCII
        # scratch folder: only our own temp files inside pc-buttons\out\work
        Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
        $swaps = @{}
        $swaps['data.rpf'] = $outRpf
        if ((Test-Path -LiteralPath $outTtpf) -and (Test-Path -LiteralPath $srcTtpf)) { $swaps['data\ttdb\ui\platform.ttpf'] = $outTtpf }
    }

    if ($dry) {
        Say 'PC buttons: DRY RUN - the mirror folder would be (re)built now with links only. Stopping.'
        exit 0
    }

    # ---- 5. mirror folder (hardlinks + junctions, idempotent, resumable) ----
    Say 'PC buttons: building the mirror folder (links only, no big copy)...'
    $script:count = 0
    if (Test-Path -LiteralPath $ready) { Remove-Item -LiteralPath $ready -Force }   # our own marker: rewritten only at the very end
    if ($regen) {
        # new cache file: drop the old swapped links in the mirror (links only; the originals/cache stay)
        foreach ($k in $swaps.Keys) { $mi = Join-Path $mirror $k; if (Test-Path -LiteralPath $mi) { Remove-LinkOnly $mi } }
    }

    function Link-File($target, $src) {
        try { New-Item -ItemType HardLink -Path $target -Value $src | Out-Null }
        catch {
            $len = (Get-Item -LiteralPath $src).Length
            if ($len -lt 64MB) { Copy-Item -LiteralPath $src -Destination $target }
            else { throw ('cannot hardlink ' + $src + ' (' + $_.Exception.Message + '). Is the game on an NTFS drive, and are the files writable by you?') }
        }
    }
    function Mirror-Dir($from, $to, $rel) {
        if (-not (Test-Path -LiteralPath $to)) { New-Item -ItemType Directory -Path $to | Out-Null }
        foreach ($item in Get-ChildItem -LiteralPath $from -Force) {
            $r = if ($rel) { $rel + '\' + $item.Name } else { $item.Name }
            $key = $r.ToLower()
            $dst = Join-Path $to $item.Name
            if ($item.Name -eq $mark -or $item.Name -eq '.ready') { continue }
            if ($swaps.ContainsKey($key)) {
                $want = Get-Item -LiteralPath $swaps[$key]
                if (Test-Path -LiteralPath $dst) {
                    if (Same-File (Get-Item -LiteralPath $dst) $want) { continue }
                    Remove-LinkOnly $dst
                }
                Link-File $dst $swaps[$key]
                $script:count++
            } elseif ($item.PSIsContainer) {
                if ($item.FullName.TrimEnd('\') -ieq $root) { continue }
                if ($item.Name.StartsWith('.')) { continue }
                $inside = @($swaps.Keys | Where-Object { $_.StartsWith($key + '\') })
                if ($inside.Count -gt 0) { Mirror-Dir $item.FullName $dst $r }
                else {
                    $ex = Get-Item -LiteralPath $dst -Force -ErrorAction SilentlyContinue
                    if ($ex -and $ex.LinkType -eq 'Junction') {
                        $t = [string]@($ex.Target)[0]
                        if ((-not (Test-Path -LiteralPath $dst)) -or ($t.TrimEnd('\') -ine $item.FullName.TrimEnd('\'))) { [IO.Directory]::Delete($dst, $false); $ex = $null }   # stale junction: only the link is removed
                    }
                    if (-not $ex) { New-Item -ItemType Junction -Path $dst -Target $item.FullName | Out-Null }
                }
            } else {
                if (Test-Path -LiteralPath $dst) {
                    if ((Get-Item -LiteralPath $dst).Length -ne $item.Length) { throw ('stale file in mirror: ' + $r + ' (the game changed). Delete the folder pc-buttons\mirror yourself (it only holds links) and start again.') }
                    continue
                }
                Link-File $dst $item.FullName
                $script:count++
                if (($script:count % 10) -eq 0) { Say ('  ' + $script:count + ' files linked...') }
            }
        }
    }
    New-Item -ItemType Directory -Force -Path $mirror | Out-Null
    Set-Content -LiteralPath (Join-Path $mirror $mark) -Value 'pc-buttons mirror created by Build-PcButtons.cmd' -Encoding ASCII
    Mirror-Dir $game $mirror ''
    if (-not (Test-Path -LiteralPath (Join-Path $mirror 'game_scarlett_master.exe'))) { throw 'mirror is missing game_scarlett_master.exe' }
    if ((Get-Item -LiteralPath $mdata).Length -ne $orig.Length) { throw 'mirror data.rpf has the wrong size' }
    $why2 = Test-MirrorReady
    if ($why2 -and $why2 -notlike 'no .ready*') { throw ('mirror check failed: ' + $why2) }
    Set-Content -LiteralPath $ready -Value $stamp -Encoding ASCII
    Say 'PC buttons: mirror ready.'
    if ($regen) { Notify 'PC keyboard/mouse button icons are ready. Starting the game.' 8 64 }
    exit 0
} catch {
    Say ''
    Say ('PC buttons ERROR: ' + $_.Exception.Message) 'Red'
    Say 'Your original game files were not changed. The game will use the Xbox button prompts. You can run it again: it resumes where it stopped.'
    Notify ('PC button icons could not be prepared:' + [Environment]::NewLine + $_.Exception.Message + [Environment]::NewLine + [Environment]::NewLine + 'The game starts with Xbox buttons. Details: logs\pc-buttons.log') 60 16
    exit 1
}
