param([int]$RootPid)
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class MemTrim {
  [DllImport("psapi.dll")] public static extern bool EmptyWorkingSet(IntPtr h);
  [DllImport("kernel32.dll")] public static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
  [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr h);
  [DllImport("kernel32.dll")] public static extern bool SetProcessWorkingSetSize(IntPtr h, IntPtr min, IntPtr max);
}
"@
$procs=Get-CimInstance Win32_Process
$ids=New-Object System.Collections.Generic.HashSet[int]; [void]$ids.Add($RootPid)
$changed=$true
while($changed){ $changed=$false; foreach($q in $procs){ if($ids.Contains([int]$q.ParentProcessId) -and -not $ids.Contains([int]$q.ProcessId)){ [void]$ids.Add([int]$q.ProcessId); $changed=$true } } }
function WsSum { $s=0; foreach($id in $ids){ $g=Get-Process -Id $id -ErrorAction SilentlyContinue; if($g){ $s += $g.WorkingSet64 } }; return $s }
$before=WsSum
foreach($id in $ids){
  $h=[MemTrim]::OpenProcess(0x1F0F,$false,$id)
  if($h -ne [IntPtr]::Zero){ [MemTrim]::EmptyWorkingSet($h) | Out-Null; [MemTrim]::SetProcessWorkingSetSize($h,[IntPtr](-1),[IntPtr](-1)) | Out-Null; [MemTrim]::CloseHandle($h) | Out-Null }
}
Start-Sleep -Seconds 2
$after=WsSum
"trim before_mb=$([math]::Round($before/1MB,1)) after_mb=$([math]::Round($after/1MB,1)) procs=$($ids.Count)"
