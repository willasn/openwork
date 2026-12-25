$root = (Get-Location).Path
$all = Get-ChildItem $root -Recurse -Force -File -ErrorAction SilentlyContinue
$total = ($all | Measure-Object -Sum Length).Sum
$target = 'apps\desktop\src-tauri\target'
$excl = $all | Where-Object { -not $_.FullName.StartsWith((Join-Path $root $target)) }
'workspace total (incl target): {0:N1} GB, {1} files' -f ($total/1GB), $all.Count
'workspace excluding target:  {0:N1} MB, {1} files' -f ((($excl | Measure-Object -Sum Length).Sum)/1MB), $excl.Count
'--- biggest non-target dirs ---'
$excl | Group-Object { $_.FullName.Substring($root.Length+1).Split('\')[0..([Math]::Min(2, $_.FullName.Substring($root.Length+1).Split('\').Count-1))] -join '\' } |
  ForEach-Object { [pscustomobject]@{ K=$_.Name; MB=[math]::Round((($_.Group | Measure-Object -Sum Length).Sum)/1MB,1) } } |
  Sort-Object MB -Descending | Select-Object -First 8 | ForEach-Object { '{0,10:N1} MB  {1}' -f $_.MB, $_.K }
'--- distinct openwork-desktop build dirs in target/debug/build ---'
$bd = Get-ChildItem 'apps\desktop\src-tauri\target\debug\build\openwork-desktop' -Directory -ErrorAction SilentlyContinue
'count: ' + $bd.Count
if ($bd) {
  $sum = ($bd | ForEach-Object { (Get-ChildItem $_.FullName -Recurse -Force -File -ErrorAction SilentlyContinue | Measure-Object -Sum Length).Sum } | Measure-Object -Sum).Sum
  'own crate build dirs total: {0:N1} MB' -f ($sum/1MB)
}
'--- target\debug\deps size ---'
$deps = Get-ChildItem 'apps\desktop\src-tauri\target\debug\deps' -Force -ErrorAction SilentlyContinue
if ($deps) {
  $f = $deps | Where-Object { -not $_.PSIsContainer }
  '{0:N1} MB, {1} files' -f ((($f | Measure-Object -Sum Length).Sum)/1MB), $f.Count
}
