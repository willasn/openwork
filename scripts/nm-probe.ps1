$i = Get-Item 'apps\desktop\node_modules' -Force
'attributes: ' + $i.Attributes
'linkType: ' + $i.LinkType
'target: ' + ($i.Target -join ',')
'--- entries ---'
Get-ChildItem 'apps\desktop\node_modules' -Force | Select-Object -ExpandProperty Name
'--- root node_modules size breakdown (top 12 via pnpm store dirs) ---'
Get-ChildItem 'node_modules\.pnpm' -Directory -ErrorAction SilentlyContinue | ForEach-Object {
  $s = (Get-ChildItem $_.FullName -Recurse -Force -File -ErrorAction SilentlyContinue | Measure-Object -Sum Length).Sum
  [pscustomobject]@{ Name = $_.Name; MB = [math]::Round($s/1MB, 1) }
} | Sort-Object MB -Descending | Select-Object -First 12 | ForEach-Object { '{0,8:N1} MB  {1}' -f $_.MB, $_.Name }
