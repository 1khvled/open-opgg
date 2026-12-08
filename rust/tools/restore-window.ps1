param([long]$Handle)
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class WShow {
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
}
"@
$h=[IntPtr]$Handle
[WShow]::ShowWindow($h,9) | Out-Null
[WShow]::SetWindowPos($h,[IntPtr]::Zero,100,100,1100,750,0x0040) | Out-Null
[WShow]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Seconds 1
'restored'
