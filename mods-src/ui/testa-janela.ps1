param($exe,$o)
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Q { [StructLayout(LayoutKind.Sequential)] public struct L{public uint c;public uint t;} [DllImport("user32.dll")] public static extern bool GetLastInputInfo(ref L l);
public static uint Idle(){ L l=new L(); l.c=8; GetLastInputInfo(ref l); return (uint)Environment.TickCount-l.t; } }
"@
$end=(Get-Date).AddMinutes(100)
while((Get-Date) -lt $end){
  $jogo=Get-Process | Where-Object { $_.ProcessName -match '^(tequila|GTA6|GTAVI|PlayGTA|larp)' }
  if(-not $jogo -and [Q]::Idle() -gt 90000){
    $p=Start-Process $exe -ArgumentList 'janela',$o -PassThru -NoNewWindow -RedirectStandardOutput "$o\out.txt" -RedirectStandardError "$o\err.txt"; $null=$p.Handle
    if(-not $p.WaitForExit(60000)){ Stop-Process -Id $p.Id; 'TEMPO ESGOTADO' }
    "exit $($p.ExitCode)"; Get-Content "$o\out.txt","$o\err.txt"
    Add-Type -AssemblyName System.Drawing
    Get-ChildItem $o -Filter *.bmp | ForEach-Object { $b=[Drawing.Bitmap]::FromFile($_.FullName); $b.Save($_.FullName.Replace('.bmp','.png')); $b.Dispose() }
    if(-not (Select-String -Path "$o\out.txt" -Pattern 'GIVEN UP' -Quiet)){ exit }
  }
  Start-Sleep 5
}
'NUNCA FICOU OCIOSO'