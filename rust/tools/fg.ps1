Add-Type @"
using System;
using System.Runtime.InteropServices;
public class FG {
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
}
"@
$h=[FG]::GetForegroundWindow(); $pid2=0; [FG]::GetWindowThreadProcessId($h,[ref]$pid2) | Out-Null
"foreground=$h pid=$pid2"
Get-Process -Id 4132 | Select-Object Id, MainWindowHandle, MainWindowTitle | Format-List | Out-String
