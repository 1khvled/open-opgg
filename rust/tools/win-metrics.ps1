Add-Type @"
using System;
using System.Runtime.InteropServices;
public class WW {
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int attr, out RECT r, int size);
  public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
$p=Get-Process -Id 11500 -ErrorAction SilentlyContinue
if(!$p){'gone';exit}
$h=$p.MainWindowHandle
$r=New-Object WW+RECT; [WW]::GetWindowRect($h,[ref]$r)|Out-Null
$c=New-Object WW+RECT; [WW]::GetClientRect($h,[ref]$c)|Out-Null
$e=New-Object WW+RECT; [WW]::DwmGetWindowAttribute($h,9,[ref]$e,16)|Out-Null
"window=$($r.Left),$($r.Top),$($r.Right),$($r.Bottom) size=$($r.Right-$r.Left)x$($r.Bottom-$r.Top)"
"client=$($c.Right)x$($c.Bottom)"
"extended=$($e.Left),$($e.Top),$($e.Right),$($e.Bottom) size=$($e.Right-$e.Left)x$($e.Bottom-$e.Top)"
"maximized=$([WW]::IsZoomed($h)) minimized=$([WW]::IsIconic($h))"
