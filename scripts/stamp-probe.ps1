$c = (Select-String -Path 'apps\desktop\src-tauri\Cargo.lock' -Pattern '^\[\[package\]\]').Count
'crates in Cargo.lock: ' + $c
'Cargo.lock   ' + (Get-Item 'apps\desktop\src-tauri\Cargo.lock').LastWriteTime
'Cargo.toml   ' + (Get-Item 'apps\desktop\src-tauri\Cargo.toml').LastWriteTime
'PROGRESS.md  ' + (Get-Item 'PROGRESS.md').LastWriteTime
'dist/index.html ' + (Get-Item 'apps\desktop\dist\index.html' -ErrorAction SilentlyContinue).LastWriteTime
'debug exe    ' + (Get-Item 'apps\desktop\src-tauri\target\debug\openwork-desktop.exe' -ErrorAction SilentlyContinue).LastWriteTime
'target count of build dirs: ' + (Get-ChildItem 'apps\desktop\src-tauri\target\debug\build' -Directory).Count
'--- dist total ---'
$d = Get-ChildItem 'apps\desktop\dist' -Recurse -Force -File
'{0:N1} MB, {1} files' -f (($d | Measure-Object -Sum Length).Sum/1MB), $d.Count
