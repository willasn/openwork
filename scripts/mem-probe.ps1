$procs = Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -match 'openwork|WebView2|msedgewebview' }
if (-not $procs) { 'no openwork / webview2 process running'; exit 0 }
foreach ($p in $procs) {
  '{0,-28} pid={1,-6} WS={2,7:N1} MB  Private={3,7:N1} MB' -f $p.ProcessName, $p.Id, ($p.WorkingSet64/1MB), ($p.PrivateMemorySize64/1MB)
}
