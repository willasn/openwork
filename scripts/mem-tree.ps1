$host_pid = (Get-Process -Name 'openwork-desktop' -ErrorAction SilentlyContinue | Select-Object -First 1).Id
if (-not $host_pid) { 'openwork-desktop not running'; exit 0 }
'openwork-desktop pid=' + $host_pid

$all = Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' OR Name='openwork-desktop.exe'"
$children = New-Object System.Collections.Generic.List[object]
function Add-Children([int]$parent) {
  foreach ($c in ($all | Where-Object { $_.ParentProcessId -eq $parent })) {
    $children.Add($c)
    Add-Children ([int]$c.ProcessId)
  }
}
Add-Children $host_pid

$totalWS = 0.0; $totalPriv = 0.0
$self = Get-Process -Id $host_pid
'{0,-22} pid={1,-6} WS={2,7:N1} MB Private={3,7:N1} MB' -f 'openwork-desktop', $host_pid, ($self.WorkingSet64/1MB), ($self.PrivateMemorySize64/1MB)
$totalWS += $self.WorkingSet64/1MB; $totalPriv += $self.PrivateMemorySize64/1MB
foreach ($c in $children) {
  $p = Get-Process -Id $c.ProcessId -ErrorAction SilentlyContinue
  if ($p) {
    '{0,-22} pid={1,-6} WS={2,7:N1} MB Private={3,7:N1} MB  ({4})' -f $p.ProcessName, $p.Id, ($p.WorkingSet64/1MB), ($p.PrivateMemorySize64/1MB), $c.CommandLine.Substring(0, [Math]::Min(90, $c.CommandLine.Length))
    $totalWS += $p.WorkingSet64/1MB; $totalPriv += $p.PrivateMemorySize64/1MB
  }
}
'--- total: WS {0:N1} MB, Private {1:N1} MB' -f $totalWS, $totalPriv
