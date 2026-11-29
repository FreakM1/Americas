<#
  Freakshow - "Preparing shaders" view (dot-sourced by Freak-Launcher.ps1; PowerShell 5.1 + WinForms, no downloads).
  Start-WarmView adds the view on top of a form, runs the warm-up in a hidden child
  (cmd.exe /c Play-Freak.cmd warmonly: same settings as the game, progress in logs\aquecimento.progress, text log logs\aquecimento.log),
  polls it with a timer (the window never freezes) and reports back through -OnDone with 10 (start the game, shaders handled)
  or 2 (cancelled: do not start the game).
  -Disabled: the warm-up is off in the settings (AQUECER=0): no child is started; the view says 'Warm-up disabled in settings' and hands over (10).
  Dev hooks: FREAK_UI_WARM_FAKE=<seconds> simulates the progress without starting anything (FREAK_UI_WARM_FAKE_RESULT=ok|incomplete|fail),
  FREAK_UI_WARM_SKIP=yes|no answers the Skip question, FREAK_WARM_CMD=<path> replaces Play-Freak.cmd, FREAK_UI_SHOT=<dir> saves warm*.png.
#>
function Wv-Color($hex) { return [System.Drawing.ColorTranslator]::FromHtml($hex) }
function Wv-Time($s) { if ($s -lt 0) { return '--:--' }; return ('{0}:{1:00}' -f [int][math]::Floor($s / 60), ([int]$s % 60)) }

function Stop-WarmChild {
    $w = $script:Wv
    if (-not $w) { return }
    try {
        if ($w.proc -and -not $w.proc.HasExited) { & taskkill /PID $w.proc.Id /T /F 2>&1 | Out-Null }
    } catch { }
    try { if ($w.progFile) { Remove-Item -LiteralPath $w.progFile -Force -ErrorAction SilentlyContinue } } catch { }
}

function Read-WarmProgress($file) {
    $r = @{ state = ''; done = 0; total = -1; missing = -1 }
    try {
        $fs = New-Object System.IO.FileStream($file, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
        $sr = New-Object System.IO.StreamReader($fs)
        $txt = $sr.ReadToEnd(); $sr.Close()
        foreach ($l in ($txt -split "`r?`n")) {
            if ($l -match '^(\w+)=(.*)$') {
                switch ($Matches[1]) {
                    'state' { $r.state = $Matches[2] }
                    'done' { $r.done = [int]$Matches[2] }
                    'total' { $r.total = [int]$Matches[2] }
                    'missing' { $r.missing = [int]$Matches[2] }
                }
            }
        }
    } catch { }
    return $r
}

function Start-WarmView {
    param($Form, [string]$Root, [scriptblock]$OnDone, [switch]$Disabled)
    $cBg = Wv-Color '#17121f'; $cCard = Wv-Color '#2f2639'; $cText = Wv-Color '#f3eef6'; $cGrey = Wv-Color '#d6cfe0'
    $cPink = Wv-Color '#e8447a'; $cOrange = Wv-Color '#f5883a'; $cLine = Wv-Color '#7a6c8a'; $cRed = Wv-Color '#ff7b7b'; $cAmber = Wv-Color '#f5b13d'
    $fTitle = New-Object System.Drawing.Font('Segoe UI Semibold', 20)
    $fBody = New-Object System.Drawing.Font('Segoe UI', 10.5)
    $fBold = New-Object System.Drawing.Font('Segoe UI Semibold', 11)
    $fSmall = New-Object System.Drawing.Font('Segoe UI', 9.5)

    $w = @{ state = 'running'; done = 0; total = -1; pct = 0.0; elapsed = 0.0; missing = -1; msg = ''; finished = $false; shot1 = $false }
    $script:Wv = $w
    $w.sw = [System.Diagnostics.Stopwatch]::StartNew()
    $w.fake = 0.0
    if ($env:FREAK_UI_WARM_FAKE) { $ft = 0.0; [void][double]::TryParse($env:FREAK_UI_WARM_FAKE, [System.Globalization.NumberStyles]::Float, [System.Globalization.CultureInfo]::InvariantCulture, [ref]$ft); $w.fake = $ft }
    $w.onDone = $OnDone; $w.cAmber = $cAmber; $w.cGrey = $cGrey
    $w.form = $Form

    # ---- panel that covers the whole window
    $panel = New-Object System.Windows.Forms.Panel
    $panel.BackColor = $cBg
    $panel.Bounds = $Form.ClientRectangle
    $panel.Anchor = 'Top,Bottom,Left,Right'
    foreach ($c in @($Form.Controls)) { try { $c.Enabled = $false } catch { } }
    $Form.Controls.Add($panel)
    $panel.Enabled = $true
    $panel.BringToFront()
    $w.panel = $panel

    $mk = {
        param($text, $font, $color)
        $l = New-Object System.Windows.Forms.Label
        $l.Text = $text; $l.Font = $font; $l.ForeColor = $color; $l.BackColor = [System.Drawing.Color]::Transparent
        $l.AutoSize = $false; $l.UseMnemonic = $false
        return $l
    }
    $w.title = & $mk 'Preparing shaders' $fTitle $cText
    $w.sub = & $mk 'First start after an update can take several minutes. Keep this window open: the game starts by itself when the shaders are ready.' $fBody $cGrey
    $w.detail = & $mk 'Starting the preparation...' $fBold $cText
    $w.time = & $mk '' $fSmall $cGrey
    $w.msg = & $mk '' $fBody $cAmber
    $bar = New-Object System.Windows.Forms.Panel
    $bar.BackColor = $cBg
    try { $bar.GetType().GetProperty("DoubleBuffered", [System.Reflection.BindingFlags]"Instance,NonPublic").SetValue($bar, $true, $null) } catch { }
    $w.bar = $bar
    $bar.add_Paint({
        param($s, $e)
        $g = $e.Graphics; $g.SmoothingMode = 'AntiAlias'
        $wv = $script:Wv
        $r = New-Object System.Drawing.RectangleF(0.5, 0.5, ($s.Width - 2), ($s.Height - 2))
        $d = [single]$r.Height
        $gp = New-Object System.Drawing.Drawing2D.GraphicsPath
        $gp.AddArc($r.X, $r.Y, $d, $d, 90, 180); $gp.AddArc(($r.Right - $d), $r.Y, $d, $d, 270, 180); $gp.CloseFigure()
        $tb = New-Object System.Drawing.SolidBrush((Wv-Color '#2f2639')); $g.FillPath($tb, $gp); $tb.Dispose()
        $fw = [single]($r.Width * [math]::Min(1.0, [math]::Max(0.0, $wv.pct)))
        if ($wv.total -le 0 -and $wv.state -eq 'running') { $fw = [single]($r.Width * 0.18) }
        if ($fw -gt 2) {
            $g.SetClip($gp)
            $fr = New-Object System.Drawing.RectangleF($r.X, $r.Y, [math]::Max($fw, $d), $r.Height)
            if ($wv.total -le 0 -and $wv.state -eq 'running') { $fr.X = [single](($wv.sw.ElapsedMilliseconds / 12) % ($r.Width + $fw) - $fw) }
            $lb = New-Object System.Drawing.Drawing2D.LinearGradientBrush($fr, (Wv-Color '#e8447a'), (Wv-Color '#f5883a'), 0.0)
            $g.FillRectangle($lb, $fr); $lb.Dispose(); $g.ResetClip()
        }
        $gp.Dispose()
    })
    $mkBtn = {
        param($text, $primary)
        $b = New-Object System.Windows.Forms.Button
        $b.Text = $text; $b.FlatStyle = 'Flat'; $b.Font = $fBold; $b.Cursor = 'Hand'; $b.UseVisualStyleBackColor = $false
        $b.Size = New-Object System.Drawing.Size(170, 42)
        if ($primary) { $b.BackColor = $cPink; $b.ForeColor = [System.Drawing.Color]::White; $b.FlatAppearance.BorderSize = 0 }
        else { $b.BackColor = $cCard; $b.ForeColor = $cText; $b.FlatAppearance.BorderColor = $cLine; $b.FlatAppearance.BorderSize = 1 }
        return $b
    }
    $w.btnCancel = & $mkBtn 'Cancel' $false
    $w.btnSkip = & $mkBtn 'Skip warm-up' $false
    $w.btnGo = & $mkBtn 'Start anyway' $true
    $w.btnClose = & $mkBtn 'Close' $false
    foreach ($c in @($w.title, $w.sub, $w.detail, $w.time, $w.msg, $bar, $w.btnCancel, $w.btnSkip, $w.btnGo, $w.btnClose)) { $panel.Controls.Add($c) }
    $w.btnGo.Visible = $false; $w.btnClose.Visible = $false

    $layout = {
        $wv = $script:Wv; $p = $wv.panel
        $cw = [math]::Min(640, $p.ClientSize.Width - 40)
        $x = [int](($p.ClientSize.Width - $cw) / 2)
        $y = [int][math]::Max(30, ($p.ClientSize.Height - 330) / 2)
        $wv.title.SetBounds($x, $y, $cw, 44); $y += 52
        $wv.sub.SetBounds($x, $y, $cw, 50); $y += 62
        $wv.bar.SetBounds($x, $y, $cw, 26); $y += 38
        $wv.detail.SetBounds($x, $y, $cw, 26); $y += 28
        $wv.time.SetBounds($x, $y, $cw, 22); $y += 34
        $wv.msg.SetBounds($x, $y, $cw, 64); $y += 76
        $bw = 170; $gap = 12
        $wv.btnSkip.Location = New-Object System.Drawing.Point($x, $y)
        $wv.btnCancel.Location = New-Object System.Drawing.Point(($x + $bw + $gap), $y)
        $wv.btnGo.Location = New-Object System.Drawing.Point($x, $y)
        $wv.btnClose.Location = New-Object System.Drawing.Point(($x + $bw + $gap), $y)
    }
    $w.layout = $layout
    $panel.add_Resize({ & $script:Wv.layout })
    & $layout

    # ---- results
    $finish = {
        param($code)
        $wv = $script:Wv
        if ($wv.finished) { return }
        $wv.finished = $true
        $wv.timer.Stop()
        if ($wv.endTimer) { $wv.endTimer.Stop() }
        Stop-WarmChild
        & $wv.onDone $code
    }
    $w.finish = $finish
    $starting = {   # "Starting the game..." for a moment, then hand over to the game
        param($why)
        $wv = $script:Wv
        if ($wv.state -eq 'starting') { return }
        $wv.state = 'starting'
        $wv.pct = 1.0
        $wv.title.Text = 'Starting the game...'
        $wv.sub.Text = 'The game window opens in a moment.'
        $wv.detail.Text = $why
        $wv.time.Text = ''
        $wv.msg.Text = ''
        foreach ($b in @($wv.btnCancel, $wv.btnSkip, $wv.btnGo, $wv.btnClose)) { $b.Visible = $false }
        $wv.bar.Invalidate()
        $wv.endTimer = New-Object System.Windows.Forms.Timer; $wv.endTimer.Interval = 1500
        $wv.endTimer.add_Tick({ $script:Wv.endTimer.Stop(); & $script:Wv.finish 10 })
        $wv.endTimer.Start()
        Wv-Shot 'warm-starting'
    }
    $w.starting = $starting
    $problem = {
        param($title, $text)
        $wv = $script:Wv
        $wv.state = 'problem'
        Stop-WarmChild
        $wv.title.Text = $title
        $wv.msg.Text = $text
        $wv.msg.ForeColor = $wv.cAmber
        $wv.sub.Text = "You can start anyway, or close this window and try again later."
        $wv.btnCancel.Visible = $false; $wv.btnSkip.Visible = $false
        $wv.btnGo.Visible = $true; $wv.btnClose.Visible = $true
        $wv.bar.Invalidate()
        Wv-Shot 'warm-problem'
    }
    $w.problem = $problem

    $w.btnCancel.add_Click({ & $script:Wv.finish 2 })
    $w.btnClose.add_Click({ & $script:Wv.finish 2 })
    $w.btnGo.add_Click({ & $script:Wv.starting 'Starting without a complete shader cache.' })
    $w.btnSkip.add_Click({
        $wv = $script:Wv
        if ($wv.state -ne 'running') { return }
        $ans = 'no'
        if ($env:FREAK_UI_WARM_SKIP) { $ans = ('' + $env:FREAK_UI_WARM_SKIP).ToLowerInvariant() }
        else {
            $r = [System.Windows.Forms.MessageBox]::Show($wv.form, 'Skip the shader warm-up? The game may stutter and take longer to look right until the shaders are prepared. Are you sure?', 'Freakshow', 'YesNo', 'Question', 'Button2')
            if ($r -eq 'Yes') { $ans = 'yes' }
        }
        if ($ans -eq 'yes') {
            Stop-WarmChild
            try { Add-Content -LiteralPath (Join-Path $wv.root 'logs\aquecimento.log') -Value ((Get-Date -Format 'yyyy-MM-dd HH:mm:ss') + '  warm-up skipped by the user (Skip warm-up)') } catch { }
            & $wv.starting 'Warm-up skipped.'
        }
    })
    # closing the window (X, Alt+F4) while the warm-up runs = Cancel: no orphan processes
    $Form.add_FormClosing({ if ($script:Wv -and -not $script:Wv.finished) { Stop-WarmChild } })

    # ---- start the warm-up (hidden child, same settings as the game) unless faked
    $w.root = $Root
    $w.disabled = [bool]$Disabled
    $w.progFile = Join-Path (Join-Path $Root 'logs') 'aquecimento.progress'
    if ($w.disabled) {   # warm-up switched off in the settings: the view still shows, says so for a moment, and the game starts
        $w.state = 'disabled'
        $w.detail.Text = 'Warm-up disabled in settings'
        $w.time.Text = ''
        $w.msg.Text = 'The game may stutter until its shaders are prepared. You can turn the warm-up on again in the settings.'
        $w.msg.ForeColor = $w.cGrey
        $w.btnSkip.Visible = $false
        $w.endTimer = New-Object System.Windows.Forms.Timer; $w.endTimer.Interval = 1600
        $w.endTimer.add_Tick({ $script:Wv.endTimer.Stop(); & $script:Wv.finish 10 })
        $w.endTimer.Start()
        $w.bar.Invalidate()
        Wv-Shot 'warm-disabled'
    }
    elseif ($w.fake -le 0) {
        try {
            $logs = Join-Path $Root 'logs'
            if (-not (Test-Path -LiteralPath $logs)) { [void](New-Item -ItemType Directory -Path $logs -Force) }
            Remove-Item -LiteralPath $w.progFile -Force -ErrorAction SilentlyContinue
            $cmdPath = $env:FREAK_WARM_CMD
            if (-not $cmdPath) { $cmdPath = Join-Path $Root 'Play-Freak.cmd' }
            $psi = New-Object System.Diagnostics.ProcessStartInfo
            $psi.FileName = 'cmd.exe'
            $psi.Arguments = '/c ""' + $cmdPath + '" warmonly"'
            $psi.WorkingDirectory = $Root
            $psi.UseShellExecute = $false
            $psi.CreateNoWindow = $true
            $psi.EnvironmentVariables['FREAK_WARM_PROGRESS'] = $w.progFile
            $w.proc = [System.Diagnostics.Process]::Start($psi)
        } catch {
            & $problem 'Could not prepare the shaders' ('The warm-up could not be started: ' + $_.Exception.Message)
        }
    }

    # ---- polling timer (UI thread, 300 ms)
    $tm = New-Object System.Windows.Forms.Timer
    $tm.Interval = 300
    $w.timer = $tm
    $tm.add_Tick({
        $wv = $script:Wv
        if ($wv.state -ne 'running') { return }
        try {
            $el = $wv.sw.Elapsed.TotalSeconds
            $wv.elapsed = $el
            if ($env:FREAK_UI_WARM_AUTOCANCEL -and $el -ge [double]$env:FREAK_UI_WARM_AUTOCANCEL) { $wv.btnCancel.PerformClick(); return }
            if ($env:FREAK_UI_WARM_AUTOSKIP -and -not $wv.skipTried -and $el -ge [double]$env:FREAK_UI_WARM_AUTOSKIP) { $wv.skipTried = $true; $wv.btnSkip.PerformClick(); return }
            $exited = $false; $code = 0
            if ($wv.fake -gt 0) {
                $frac = [math]::Min(1.0, $el / $wv.fake)
                $wv.total = 1200; $wv.done = [int]($frac * 1200)
                if ($frac -ge 1.0) { $exited = $true; $code = 0; if ($env:FREAK_UI_WARM_FAKE_RESULT -eq 'incomplete') { $code = 3; $wv.missing = 37 } elseif ($env:FREAK_UI_WARM_FAKE_RESULT -eq 'fail') { $code = 1 } }
            } else {
                $pr = Read-WarmProgress $wv.progFile
                if ($pr.total -gt 0) { $wv.total = $pr.total; $wv.done = $pr.done }
                if ($pr.missing -ge 0) { $wv.missing = $pr.missing }
                if ($pr.state -eq 'checking') { $wv.msg.Text = 'Checking the cache...'; $wv.msg.ForeColor = $wv.cGrey }
                if ($wv.proc -and $wv.proc.HasExited) { $exited = $true; $code = $wv.proc.ExitCode; $wv.final = $pr }
            }
            if ($wv.total -gt 0) {
                $wv.pct = [math]::Min(1.0, $wv.done / $wv.total)
                $left = -1; if ($wv.done -gt 0) { $left = $el / $wv.done * ($wv.total - $wv.done) }
                $wv.detail.Text = ('{0} of {1} pipelines  -  {2}%' -f $wv.done, $wv.total, [int](100 * $wv.pct))
                $wv.time.Text = ('Elapsed {0}      Left about {1}' -f (Wv-Time $el), (Wv-Time $left))
                if ($env:FREAK_UI_SHOT -and -not $wv.shot1 -and $wv.pct -ge 0.5) { $wv.shot1 = $true; $wv.bar.Invalidate(); Wv-Shot 'warm' }
            } else {
                $wv.detail.Text = 'Looking at the shader cache...'
                $wv.time.Text = ('Elapsed {0}' -f (Wv-Time $el))
            }
            $wv.bar.Invalidate()
            if ($exited) {
                if ($code -eq 0) {
                    $wv.pct = 1.0
                    & $wv.starting 'Shaders ready'
                } elseif ($code -eq 3) {
                    $st = ''; if ($wv.final) { $st = $wv.final.state }
                    $txt = 'The shader cache is not complete'
                    if ($wv.missing -gt 0) { $txt += ' (' + $wv.missing + ' pipelines missing)' }
                    if ($st -eq 'timeout') { $txt = 'The warm-up time limit was reached' }
                    $txt += '. Starting now may be slow and stuttery. The rest continues next time. Details: logs\aquecimento.log'
                    & $wv.problem 'Shaders are not fully ready' $txt
                } else {
                    & $wv.problem 'The shader warm-up failed' ('The warm-up ended with code ' + $code + '. You can start the game anyway; it may stutter. Details: logs\aquecimento.log')
                }
            }
        } catch { }
    })
    $tm.Start()
}

function Wv-Shot([string]$name) {
    if (-not $env:FREAK_UI_SHOT) { return }
    try {
        [System.Windows.Forms.Application]::DoEvents()
        # the view covers the whole window: capture the panel itself (Form.DrawToBitmap paints overlapping siblings in the wrong order)
        $pn = $script:Wv.panel
        $bmp = New-Object System.Drawing.Bitmap($pn.Width, $pn.Height)
        $pn.DrawToBitmap($bmp, (New-Object System.Drawing.Rectangle(0, 0, $pn.Width, $pn.Height)))
        $bmp.Save((Join-Path $env:FREAK_UI_SHOT ($name + '.png')), [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
    } catch { }
}