# Makes the public installer: the compiled program with the package of the mods (a zip) after it.
# The animations of Velvet and the extra poses of Lucia Emotes are not in it: the installer downloads them from BBC Mods when asked.
param(
  [Parameter(Mandatory)][string]$Version,
  [Parameter(Mandatory)][string]$Dll,
  [Parameter(Mandatory)][string]$PresetInstaller,
  [Parameter(Mandatory)][string]$Program,
  [Parameter(Mandatory)][string]$OutFile
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
$list = New-Object 'Collections.Generic.List[object]'
$list.Add(@('mods/TOJI.dll', $Dll))
$list.Add(@('VI-Body-Preset-Installer.exe', $PresetInstaller))
$list.Add(@('mods/TOJI-CREDITOS.txt', "$PSScriptRoot\TOJI-CREDITOS.txt"))
$list.Add(@('mods/TOJI-LICENSE.txt', "$PSScriptRoot\..\LICENSE"))
$list.Add(@('mods/TOJI-LICENSE-Persistent-Makeup.txt', "$PSScriptRoot\..\mods-src\payload\native\persistent_makeup.LICENSE"))
# Only our own settings: OStimGTA itself is never in the package, and a file that is there is not replaced.
$list.Add(@('mods/TOJIHook/vice/OStimGTA.ini', "$PSScriptRoot\OStimGTA.ini"))
foreach ($f in Get-ChildItem "$PSScriptRoot\presets-de-fabrica" -File) { $list.Add(@("mods/body_studio/presets/$($f.Name)", $f.FullName)) }
$base = (Resolve-Path "$PSScriptRoot\pacote").Path
foreach ($f in Get-ChildItem $base -Recurse -File) { $list.Add(@($f.FullName.Substring($base.Length + 1).Replace('\', '/'), $f.FullName)) }

$memory = New-Object IO.MemoryStream
$zip = New-Object IO.Compression.ZipArchive($memory, [IO.Compression.ZipArchiveMode]::Create, $true)
$info = $zip.CreateEntry('toji-pacote.json').Open()
$bytes = [Text.Encoding]::UTF8.GetBytes((@{ version = $Version } | ConvertTo-Json -Compress))
$info.Write($bytes, 0, $bytes.Length); $info.Dispose()
foreach ($name in 'mods/TOJIHook/scripts/', 'mods/TOJIHook/plugins/') { $null = $zip.CreateEntry($name) }
foreach ($item in $list) {
  $to = $zip.CreateEntry($item[0], [IO.Compression.CompressionLevel]::Optimal).Open()
  $from = [IO.File]::OpenRead((Resolve-Path $item[1]).Path)
  $from.CopyTo($to); $from.Dispose(); $to.Dispose()
}
$zip.Dispose()
$out = [IO.File]::Create($OutFile)
$exe = [IO.File]::OpenRead((Resolve-Path $Program).Path); $exe.CopyTo($out); $exe.Dispose()
$memory.Position = 0; $memory.CopyTo($out); $out.Dispose()
"$($list.Count) files, version $Version, $([Math]::Round((Get-Item $OutFile).Length / 1MB, 1)) MB"
$list | ForEach-Object { "  $($_[0])" }