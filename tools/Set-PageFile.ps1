<#
 Set-PageFile.ps1: sets a fixed Windows page file (virtual memory) so the emulator does not run out of commit memory.
 It asks for administrator rights (UAC prompt: click Yes), sets C: (or -Drive) to Initial 32768 MB / Maximum 65536 MB,
 and asks you to restart Windows. Undo: System Properties > Advanced > Performance Settings > Advanced > Virtual memory >
 "Automatically manage paging file size for all drives".
#>
param([string]$Drive = 'C:', [int]$InitialMB = 32768, [int]$MaximumMB = 65536)
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    Write-Host 'Asking for administrator rights (click Yes in the Windows prompt)...'
    $a = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$($MyInvocation.MyCommand.Path)`"", '-Drive', $Drive, '-InitialMB', $InitialMB, '-MaximumMB', $MaximumMB)
    Start-Process powershell.exe -Verb RunAs -ArgumentList $a -Wait
    exit 0
}
$free = [math]::Round((Get-PSDrive ($Drive.TrimEnd(':'))).Free / 1MB)
if ($free -lt ($MaximumMB + 2048)) { $MaximumMB = [math]::Max($InitialMB, $free - 2048); Write-Host "Little free space: maximum lowered to $MaximumMB MB" }
$cs = Get-CimInstance Win32_ComputerSystem
if ($cs.AutomaticManagedPagefile) { Set-CimInstance -InputObject $cs -Property @{ AutomaticManagedPagefile = $false } }
$name = "$Drive\pagefile.sys"
$cur = Get-CimInstance Win32_PageFileSetting | Where-Object { $_.Name -ieq $name }
if ($cur) { Set-CimInstance -InputObject $cur -Property @{ InitialSize = $InitialMB; MaximumSize = $MaximumMB } }
else { New-CimInstance -ClassName Win32_PageFileSetting -Property @{ Name = $name; InitialSize = [uint32]$InitialMB; MaximumSize = [uint32]$MaximumMB } | Out-Null }
Get-CimInstance Win32_PageFileSetting | Select-Object Name, InitialSize, MaximumSize | Format-Table -AutoSize
Write-Host "Done: $name = $InitialMB .. $MaximumMB MB. RESTART WINDOWS for it to take effect."
Read-Host 'Press Enter to close'