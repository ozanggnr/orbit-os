<#
  Looks at and acts on the real Windows desktop for scripts/e2e-shell.mjs. Reads one command per line
  from stdin and answers each with one line of JSON. Ends when stdin closes.

  Safety: reports window classes, process ids and positions, never window titles or contents. The only
  windows it closes are its own stand-in "other app" windows; `minimize` and `top` act on the window that
  the caller names. It stops no process.

    windows <pid>        top-level windows of a process
    front                the active window
    above <hwnd>         number of visible windows above / below a window, and whether the desktop is above
    at <x> <y>           top-level window under a point, as the mouse sees it
    keys <VK,VK,...> [pid]  presses the keys together (virtual key codes, decimal); with a pid only if
                         that process is in front, so that no other program gets them
    allow <pid>          lets a process take the focus, as Explorer does for a program that the user starts
    hold <VK> <ms>       holds one key down for a while
    click <x> <y>        left click, then puts the pointer back
    move <x> <y>         moves the pointer
    notification         SHQueryUserNotificationState
    other <normal|full>  opens the stand-in window and activates it
    other close          closes it
    tray <pid>           opens the tray menu of a process, like a right click on its icon
    minimize <hwnd>      minimizes a window
    top <hwnd>           keeps a window above all others, without activating it
#>
$ErrorActionPreference = 'Stop'

Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;

public static class Probe {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] struct KEYBDINPUT { public ushort vk, scan; public uint flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Sequential)] struct MOUSEINPUT { public int dx, dy; public uint data, flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Explicit)] struct UNION { [FieldOffset(0)] public MOUSEINPUT mi; [FieldOffset(0)] public KEYBDINPUT ki; }
  [StructLayout(LayoutKind.Sequential)] struct INPUT { public uint type; public UNION u; }
  delegate bool EnumProc(IntPtr h, IntPtr p);

  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr p);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern bool AllowSetForegroundWindow(uint pid);
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern uint SendInput(uint n, INPUT[] i, int size);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr h, int c);
  [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr c);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr p, IntPtr a, string c, string t);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int size);
  [DllImport("shell32.dll")] static extern int SHQueryUserNotificationState(out int s);

  static Form other;
  static IntPtr otherHandle;

  public static void Start() { SetProcessDpiAwarenessContext(new IntPtr(-4)); }

  static string Class(IntPtr h) { var s = new StringBuilder(128); GetClassNameW(h, s, 128); return s.ToString(); }
  static uint Pid(IntPtr h) { uint p; GetWindowThreadProcessId(h, out p); return p; }
  static string B(bool b) { return b ? "true" : "false"; }
  static List<IntPtr> All() { var l = new List<IntPtr>(); EnumWindows((h, p) => { l.Add(h); return true; }, IntPtr.Zero); return l; }
  static bool Shown(IntPtr h) { int c; DwmGetWindowAttribute(h, 14, out c, 4); return c == 0 && IsWindowVisible(h); }
  static bool Desktop(IntPtr h) { return FindWindowExW(h, IntPtr.Zero, "SHELLDLL_DefView", null) != IntPtr.Zero; }

  static string Describe(IntPtr h) {
    RECT r; GetWindowRect(h, out r);
    return string.Format("{{\"hwnd\":{0},\"pid\":{1},\"class\":\"{2}\",\"visible\":{3},\"minimized\":{4},\"style\":{5},\"exStyle\":{6},\"x\":{7},\"y\":{8},\"width\":{9},\"height\":{10},\"parent\":\"{11}\",\"isOther\":{12}}}",
      h.ToInt64(), Pid(h), Class(h), B(IsWindowVisible(h)), B(IsIconic(h)), (uint)GetWindowLongPtrW(h, -16).ToInt64(),
      (uint)GetWindowLongPtrW(h, -20).ToInt64(), r.L, r.T, r.R - r.L, r.B - r.T, Class(GetAncestor(h, 1)), B(otherHandle != IntPtr.Zero && otherHandle == h));
  }

  public static string Windows(uint pid) {
    var l = new List<string>();
    foreach (var h in All()) if (Pid(h) == pid) l.Add(Describe(h));
    return "[" + string.Join(",", l.ToArray()) + "]";
  }
  public static string Front() { var h = GetForegroundWindow(); return h == IntPtr.Zero ? "null" : Describe(h); }
  public static string Above(long hwnd) {
    int above = 0, below = 0; bool seen = false, desktop = false;
    foreach (var h in All()) {
      if (h.ToInt64() == hwnd) { seen = true; continue; }
      if (!Shown(h) || IsIconic(h)) continue;
      if (Desktop(h)) { if (!seen) desktop = true; continue; }
      if (Class(h) == "WorkerW" || Class(h) == "Progman") continue;
      if (seen) below++; else above++;
    }
    return string.Format("{{\"above\":{0},\"below\":{1},\"desktopAbove\":{2},\"found\":{3}}}", above, below, B(desktop), B(seen));
  }
  public static string At(int x, int y) {
    var h = WindowFromPoint(new POINT { X = x, Y = y });
    return Describe(GetAncestor(h, 2));
  }
  static INPUT Key(ushort vk, bool up) {
    var i = new INPUT { type = 1 }; i.u.ki = new KEYBDINPUT { vk = vk, flags = up ? 2u : 0u }; return i;
  }
  public static string KeysTo(ushort[] vks, uint pid) {
    if (Pid(GetForegroundWindow()) != pid) throw new Exception("the process is not in front; no key was pressed");
    return Keys(vks);
  }
  public static string Allow(uint pid) { return B(AllowSetForegroundWindow(pid)); }
  public static string Keys(ushort[] vks) {
    var l = new List<INPUT>();
    foreach (var v in vks) l.Add(Key(v, false));
    for (int n = vks.Length - 1; n >= 0; n--) l.Add(Key(vks[n], true));
    return SendInput((uint)l.Count, l.ToArray(), Marshal.SizeOf(typeof(INPUT))).ToString();
  }
  public static string Hold(ushort vk, int ms) {
    SendInput(1, new[] { Key(vk, false) }, Marshal.SizeOf(typeof(INPUT)));
    try { Thread.Sleep(ms); } finally { SendInput(1, new[] { Key(vk, true) }, Marshal.SizeOf(typeof(INPUT))); }
    return "true";
  }
  public static string Move(int x, int y) {
    SetCursorPos(x, y);
    var i = new INPUT { type = 0 }; i.u.mi = new MOUSEINPUT { dx = 1, flags = 1 };
    return SendInput(1, new[] { i }, Marshal.SizeOf(typeof(INPUT))).ToString();
  }
  public static string Click(int x, int y) {
    POINT before; GetCursorPos(out before);
    SetCursorPos(x, y); Thread.Sleep(80);
    foreach (uint flag in new uint[] { 2, 4 }) {
      var i = new INPUT { type = 0 }; i.u.mi = new MOUSEINPUT { flags = flag };
      SendInput(1, new[] { i }, Marshal.SizeOf(typeof(INPUT))); Thread.Sleep(40);
    }
    Thread.Sleep(80); SetCursorPos(before.X, before.Y);
    return "true";
  }
  public static string Notification() { int s; SHQueryUserNotificationState(out s); return s.ToString(); }
  public static string Top(long hwnd) { return B(SetWindowPos(new IntPtr(hwnd), new IntPtr(-1), 0, 0, 0, 0, 0x13)); }
  public static string Minimize(long hwnd) { return B(ShowWindowAsync(new IntPtr(hwnd), 6)); }

  public static string Other(string mode) {
    if (other != null) { other.Invoke((Action)(() => other.Close())); other = null; otherHandle = IntPtr.Zero; }
    if (mode == "close") return "true";
    var ready = new ManualResetEvent(false);
    var t = new Thread(() => {
      var f = new Form { Text = "Orbit OS test window", StartPosition = FormStartPosition.Manual, ShowInTaskbar = true };
      if (mode == "full") {
        f.FormBorderStyle = FormBorderStyle.None; f.TopMost = true; f.Bounds = Screen.PrimaryScreen.Bounds;
      } else { f.Bounds = new System.Drawing.Rectangle(200, 200, 600, 400); }
      f.Shown += (s, e) => { other = f; otherHandle = f.Handle; ready.Set(); };
      Application.Run(f);
    });
    t.SetApartmentState(ApartmentState.STA); t.IsBackground = true; t.Start(); ready.WaitOne(5000);
    // Windows lets a process take the focus after it has produced input.
    Keys(new ushort[] { 0x12 });
    other.Invoke((Action)(() => { SetForegroundWindow(otherHandle); other.Activate(); }));
    return B(GetForegroundWindow() == otherHandle);
  }
  public static string Tray(uint pid) {
    IntPtr h = IntPtr.Zero;
    while ((h = FindWindowExW(IntPtr.Zero, h, "tray_icon_app", null)) != IntPtr.Zero)
      if (Pid(h) == pid) return B(PostMessageW(h, 6002, IntPtr.Zero, new IntPtr(0x205)));
    return "false";
  }
}
'@

[Probe]::Start()
while ($null -ne ($line = [Console]::In.ReadLine())) {
  $name, $rest = $line.Trim() -split '\s+'
  $first = @($rest)[0]
  try {
    $answer = switch ($name) {
      'windows' { [Probe]::Windows([uint32]$first) }
      'front' { [Probe]::Front() }
      'above' { [Probe]::Above([long]$first) }
      'at' { [Probe]::At([int]$rest[0], [int]$rest[1]) }
      'keys' {
        $codes = [uint16[]]($first -split ',')
        if (@($rest).Count -gt 1) { [Probe]::KeysTo($codes, [uint32]$rest[1]) } else { [Probe]::Keys($codes) }
      }
      'allow' { [Probe]::Allow([uint32]$first) }
      'hold' { [Probe]::Hold([uint16]$rest[0], [int]$rest[1]) }
      'click' { [Probe]::Click([int]$rest[0], [int]$rest[1]) }
      'move' { [Probe]::Move([int]$rest[0], [int]$rest[1]) }
      'notification' { [Probe]::Notification() }
      'other' { [Probe]::Other($first) }
      'tray' { [Probe]::Tray([uint32]$first) }
      'top' { [Probe]::Top([long]$first) }
      'minimize' { [Probe]::Minimize([long]$first) }
      default { '{"error":"unknown command"}' }
    }
  } catch { $answer = ConvertTo-Json -Compress @{ error = $_.Exception.Message } }
  [Console]::Out.WriteLine($answer)
  [Console]::Out.Flush()
}
[void][Probe]::Other('close')
