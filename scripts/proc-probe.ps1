'--- node processes ---'
Get-CimInstance Win32_Process -Filter "Name='node.exe'" | ForEach-Object { '{0}  pid={1}  {2}' -f $_.CommandLine.Substring(0,[Math]::Min(160,$_.CommandLine.Length)), $_.ProcessId, '' }
'--- webview2 child command lines (openwork) ---'
$hp = (Get-Process -Name 'openwork-desktop' -ErrorAction SilentlyContinue | Select-Object -First 1).Id
if ($hp) {
  Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object { $_.ParentProcessId -eq $hp } | ForEach-Object { '{0} pid={1} :: {2}' -f $_.Name, $_.ProcessId, $_.CommandLine.Substring(0,[Math]::Min(300,$_.CommandLine.Length)) }
}
'--- dist files top 10 ---'
Get-ChildItem 'apps\desktop\dist' -Recurse -Force -File | Sort-Object Length -Descending | Select-Object -First 10 | ForEach-Object { '{0,8:N0} KB  {1}' -f ($_.Length/1KB), $_.FullName.Substring((Get-Location).Path.Length+1) }
