$targets = @(
  'node_modules',
  'apps\desktop\node_modules',
  'apps\desktop\dist',
  'apps\desktop\src-tauri\target',
  'apps\desktop\src-tauri\target\debug',
  'apps\desktop\src-tauri\target\release'
)
foreach ($p in $targets) {
  if (Test-Path $p) {
    $files = Get-ChildItem $p -Recurse -Force -File -ErrorAction SilentlyContinue
    $sum = ($files | Measure-Object -Sum Length).Sum
    '{0,-45} {1,10:N1} MB  {2,8} files' -f $p, ($sum/1MB), $files.Count
  } else {
    '{0,-45} {1}' -f $p, '(not found)'
  }
}
'--- top-level dirs ---'
Get-ChildItem -Force -Directory | ForEach-Object { '{0,-20} {1}' -f $_.Name, (Test-Path (Join-Path $_.FullName 'node_modules')) }
