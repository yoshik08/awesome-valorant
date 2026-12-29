# Reads a process id per line; answers with that process and all its children: how many, private bytes, CPU seconds.
while ($line = [Console]::In.ReadLine()) {
  $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId
  $ids = [System.Collections.Generic.List[int]]::new(); $ids.Add([int]$line)
  for ($i = 0; $i -lt $ids.Count; $i++) { foreach ($p in $all) { if ($p.ParentProcessId -eq $ids[$i] -and -not $ids.Contains([int]$p.ProcessId)) { $ids.Add([int]$p.ProcessId) } } }
  $m = 0; $c = 0.0; $n = 0
  foreach ($id in $ids) { try { $p = [System.Diagnostics.Process]::GetProcessById($id); $m += $p.PrivateMemorySize64; $c += $p.TotalProcessorTime.TotalSeconds; $n++ } catch {} }
  [Console]::Out.WriteLine((@{ n = $n; mb = [math]::Round($m / 1MB, 1); cpu = $c; at = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() } | ConvertTo-Json -Compress))
  [Console]::Out.Flush()
}
