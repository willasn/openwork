$names = @('node','cargo','rustc','openwork-desktop')
'--- memory of dev toolchain processes ---'
$tot = 0.0
foreach ($n in $names) {
  Get-Process -Name $n -ErrorAction SilentlyContinue | ForEach-Object {
    '{0,-20} pid={1,-6} WS={2,8:N1} MB Private={3,8:N1} MB' -f $_.ProcessName, $_.Id, ($_.WorkingSet64/1MB), ($_.PrivateMemorySize64/1MB)
    $tot += $_.WorkingSet64/1MB
  }
}
'total WS of node/cargo/rustc/openwork-desktop: {0:N1} MB' -f $tot
'--- rust build artifacts (sizes) ---'
foreach ($f in @('apps\desktop\src-tauri\target\debug\openwork-desktop.exe','apps\desktop\src-tauri\target\debug\deps\openwork_lib.dll')) {
  if (Test-Path $f) { '{0:N1} MB  {1}' -f ((Get-Item $f).Length/1MB), $f } else { '(missing) ' + $f }
}
'--- cargo registry cache ---'
foreach ($p in @("$env:USERPROFILE\.cargo\registry\cache","$env:USERPROFILE\.cargo\registry\src","$env:USERPROFILE\.cargo\registry\index")) {
  if (Test-Path $p) {
    $s = (Get-ChildItem $p -Recurse -Force -File -ErrorAction SilentlyContinue | Measure-Object -Sum Length).Sum
    '{0,9:N1} MB  {1}' -f ($s/1MB), $p
  } else { '(missing) ' + $p }
}
'--- pnpm store ---'
$store = (pnpm store path 2>$null)
if ($store -and (Test-Path $store)) {
  $s = (Get-ChildItem $store -Recurse -Force -File -ErrorAction SilentlyContinue | Measure-Object -Sum Length).Sum
  'pnpm store: {0:N1} MB  ({1})' -f ($s/1MB), $store
} else { 'pnpm store path not resolved' }
