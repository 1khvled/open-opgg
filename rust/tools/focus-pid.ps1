param([int]$ProcessId, [switch]$Away)
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class FocusWin {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr FindWindow(string cls, string title);
}
"@
if ($Away) {
  $h = [FocusWin]::FindWindow('Shell_TrayWnd', $null)
  if ($h -eq [IntPtr]::Zero) { $h = [FocusWin]::FindWindow('Progman', $null) }
  [FocusWin]::SetForegroundWindow($h) | Out-Null
  'focused away'
} else {
  $p = Get-Process -Id $ProcessId
  [FocusWin]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
  'focused app'
}
