# Какие процессы держат сессии звука на устройстве вывода по умолчанию.
# Discord при показе окна берёт звук процесса окна и его прямых потомков —
# сессия плеера должна быть у прямого потомка pip-player.exe.
#   powershell -File tools\audio-sessions.ps1
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class MMDeviceEnumeratorCo {}
[Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDeviceEnumerator {
  int NotImpl1();
  [PreserveSig] int GetDefaultAudioEndpoint(int dataFlow, int role, out IMMDevice dev);
}
[Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDevice {
  [PreserveSig] int Activate(ref Guid iid, int ctx, IntPtr p, [MarshalAs(UnmanagedType.IUnknown)] out object o);
}
[Guid("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioSessionManager2 {
  int NotImpl1(); int NotImpl2();
  [PreserveSig] int GetSessionEnumerator(out IAudioSessionEnumerator e);
}
[Guid("E2F5BB11-0570-40CA-ACDD-3AA01277DEE8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioSessionEnumerator {
  [PreserveSig] int GetCount(out int n);
  [PreserveSig] int GetSession(int i, out IAudioSessionControl2 s);
}
[Guid("bfb7ff88-7239-4fc9-8fa2-07c950be9c6d"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioSessionControl2 {
  [PreserveSig] int GetState(out int state);
  int NotImpl1(); int NotImpl2(); int NotImpl3(); int NotImpl4(); int NotImpl5(); int NotImpl6(); int NotImpl7(); int NotImpl8();
  int NotImpl9(); int NotImpl10();
  [PreserveSig] int GetProcessId(out uint pid);
}
public static class AudioSessions {
  public static List<string> List() {
    var r = new List<string>();
    var en = (IMMDeviceEnumerator)new MMDeviceEnumeratorCo();
    IMMDevice dev; Marshal.ThrowExceptionForHR(en.GetDefaultAudioEndpoint(0, 1, out dev));
    var iid = typeof(IAudioSessionManager2).GUID; object o;
    Marshal.ThrowExceptionForHR(dev.Activate(ref iid, 23, IntPtr.Zero, out o));
    IAudioSessionEnumerator se; Marshal.ThrowExceptionForHR(((IAudioSessionManager2)o).GetSessionEnumerator(out se));
    int n; se.GetCount(out n);
    for (int i = 0; i < n; i++) {
      IAudioSessionControl2 s; se.GetSession(i, out s);
      int st; s.GetState(out st); uint pid; s.GetProcessId(out pid);
      r.Add(pid + ":" + st);
    }
    return r;
  }
}
'@
$procs = @{}; Get-CimInstance Win32_Process | ForEach-Object { $procs[[int]$_.ProcessId] = $_ }
foreach ($e in [AudioSessions]::List()) {
  $pid_, $st = $e.Split(':'); $p = $procs[[int]$pid_]
  if (-not $p) { continue }
  $parent = $procs[[int]$p.ParentProcessId]
  $type = if ($p.CommandLine -match '--type=([\w-]+)') { $matches[1] } else { 'main' }
  $state = @('неактивна', 'играет', 'закрыта')[[int]$st]
  '{0,-22} {1,6} {2,-10} {3,-10} родитель: {4} ({5})' -f $p.Name, $pid_, $type, $state, $parent.Name, $p.ParentProcessId
}
