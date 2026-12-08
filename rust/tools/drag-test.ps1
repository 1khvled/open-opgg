param([int]$ProcessId, [int]$X=600, [int]$Y=16)
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class DragTest {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
$p = Get-Process -Id $ProcessId
$h = $p.MainWindowHandle
[DragTest]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Milliseconds 500
$r0 = New-Object DragTest+RECT; [DragTest]::GetWindowRect($h,[ref]$r0) | Out-Null
[DragTest]::SetCursorPos($X,$Y) | Out-Null
Start-Sleep -Milliseconds 200
[DragTest]::mouse_event(0x0002,0,0,0,[UIntPtr]::Zero)
Start-Sleep -Milliseconds 300
for($i=1;$i -le 10;$i++){ [DragTest]::SetCursorPos($X+$i*10,$Y) | Out-Null; Start-Sleep -Milliseconds 30 }
[DragTest]::mouse_event(0x0004,0,0,0,[UIntPtr]::Zero)
Start-Sleep -Milliseconds 500
$r1 = New-Object DragTest+RECT; [DragTest]::GetWindowRect($h,[ref]$r1) | Out-Null
"before=$($r0.Left),$($r0.Top) after=$($r1.Left),$($r1.Top) moved=$([bool]($r0.Left -ne $r1.Left -or $r0.Top -ne $r1.Top))"
