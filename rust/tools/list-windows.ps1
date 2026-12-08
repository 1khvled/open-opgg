Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class WinEnum {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
$targetPid = [uint32]$args[0]
$rows = New-Object System.Collections.ArrayList
$cb = [WinEnum+EnumProc]{ param($h,$l)
  $pid2=0; [WinEnum]::GetWindowThreadProcessId($h,[ref]$pid2) | Out-Null
  if($pid2 -eq $targetPid){
    $t=New-Object System.Text.StringBuilder 512; [WinEnum]::GetWindowTextW($h,$t,512) | Out-Null
    $c=New-Object System.Text.StringBuilder 256; [WinEnum]::GetClassNameW($h,$c,256) | Out-Null
    $r=New-Object WinEnum+RECT; [WinEnum]::GetWindowRect($h,[ref]$r) | Out-Null
    [void]$rows.Add([pscustomobject]@{Handle=$h; Visible=[WinEnum]::IsWindowVisible($h); Title=$t.ToString(); Class=$c.ToString(); Rect="$($r.Left),$($r.Top),$($r.Right),$($r.Bottom)"})
  }
  return $true
}
[WinEnum]::EnumWindows($cb,[IntPtr]::Zero) | Out-Null
$rows | Format-Table -AutoSize | Out-String -Width 200
