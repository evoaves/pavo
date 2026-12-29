# Tiến trình hỏi cây không ngừng và nghe sự kiện, như một trình đọc. `uia_stress.ps1` mở và tắt nó.
param([Parameter(Mandatory)][long]$Window, [int]$Seconds = 120)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -ReferencedAssemblies UIAutomationClient, UIAutomationTypes, "$PSHOME/WindowsBase.dll", System.Console, System.Threading, System.Threading.Thread, System.Runtime.InteropServices -TypeDefinition @'
using System; using System.Diagnostics; using System.Threading; using System.Windows.Automation;
public static class Query {
  static int events, nodes;
  static void Walk(AutomationElement e) {
    nodes++; var i = e.Current; var _ = i.Name; var r = i.BoundingRectangle; object p;
    if (e.TryGetCurrentPattern(TextPattern.Pattern, out p)) ((TextPattern)p).DocumentRange.GetText(-1);
    for (var c = TreeWalker.RawViewWalker.GetFirstChild(e); c != null; c = TreeWalker.RawViewWalker.GetNextSibling(c)) Walk(c);
  }
  public static void Run(IntPtr h, int seconds) {
    var root = AutomationElement.FromHandle(h); int walks = 0, gone = 0;
    Automation.AddAutomationFocusChangedEventHandler((s, a) => Interlocked.Increment(ref events));
    Automation.AddAutomationPropertyChangedEventHandler(root, TreeScope.Subtree, (s, a) => Interlocked.Increment(ref events), AutomationElement.NameProperty, ValuePattern.ValueProperty);
    Automation.AddAutomationEventHandler(TextPattern.TextSelectionChangedEvent, root, TreeScope.Subtree, (s, a) => Interlocked.Increment(ref events));
    Console.WriteLine("sẵn sàng"); Console.Out.Flush();
    var sw = Stopwatch.StartNew(); long next = 500;
    while (sw.Elapsed.TotalSeconds < seconds) {
      try { Walk(root); walks++; }
      catch (ElementNotAvailableException) { gone++; Thread.Sleep(1); }
      catch (System.Runtime.InteropServices.COMException) { gone++; Thread.Sleep(1); }
      if (sw.ElapsedMilliseconds >= next) { next += 500; Console.WriteLine("lượt={0} node={1} sự_kiện={2} node_vừa_mất={3}", walks, nodes, events, gone); Console.Out.Flush(); }
    }
  }
}
'@
[Console]::OutputEncoding = [Text.Encoding]::UTF8
[Query]::Run([IntPtr]$Window, $Seconds)
