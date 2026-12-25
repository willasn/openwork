$root = 'apps\desktop\src-tauri\target\debug'
'--- biggest files in target\debug (top 25) ---'
Get-ChildItem $root -Recurse -Force -File -ErrorAction SilentlyContinue |
  Sort-Object Length -Descending | Select-Object -First 25 |
  ForEach-Object { '{0,10:N1} MB  {1}' -f ($_.Length/1MB), $_.FullName.Substring((Get-Location).Path.Length+1) }

'--- biggest subdirs of target\debug (top 15) ---'
Get-ChildItem $root -Force -Directory -ErrorAction SilentlyContinue | ForEach-Object {
  $s = (Get-ChildItem $_.FullName -Recurse -Force -File -ErrorAction SilentlyContinue | Measure-Object -Sum Length).Sum
  [pscustomobject]@{ Name = $_.Name; MB = [math]::Round($s/1MB,1) }
} | Sort-Object MB -Descending | Select-Object -First 15 | ForEach-Object { '{0,10:N1} MB  {1}' -f $_.MB, $_.Name }

'--- count of files >100MB ---'
$big = Get-ChildItem $root -Recurse -Force -File -ErrorAction SilentlyContinue | Where-Object { $_.Length -gt 100MB }
'count: {0}, total {1:N1} MB' -f $big.Count, (($big | Measure-Object -Sum Length).Sum/1MB)

'--- pdb total ---'
$pdb = Get-ChildItem $root -Recurse -Force -File -ErrorAction SilentlyContinue | Where-Object { $_.Extension -eq '.pdb' }
'pdb: {0} files, {1:N1} MB' -f $pdb.Count, (($pdb | Measure-Object -Sum Length).Sum/1MB)
