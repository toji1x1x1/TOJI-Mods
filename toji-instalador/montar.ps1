# Monta "TOJI-Instalador.exe": o programa compilado com o pacote dos mods (zip) no final.
param(
  [Parameter(Mandatory)][string]$Version,
  [string]$Dll = "$PSScriptRoot\..\mods-src\payload\target\release\TOJI.dll",
  [Parameter(Mandatory)][string]$ModsFolder,
  [Parameter(Mandatory)][string]$PresetInstaller,
  [Parameter(Mandatory)][string]$Hook,
  [string]$OutFile = "$PSScriptRoot\TOJI-Instalador.exe"
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
$root = $PSScriptRoot
$program = "$root\target\release\toji-instalador.exe"

$list = New-Object 'Collections.Generic.List[object]'
$list.Add(@('mods/TOJI.dll', $Dll))
$list.Add(@('mods/TOJIHook.dll', $Hook))
$list.Add(@('mods/TOJI-CREDITOS.txt', "$root\TOJI-CREDITOS.txt"))
$list.Add(@('VI-Body-Preset-Installer.exe', $PresetInstaller))
# So as nossas preferencias (o OStimGTA nao vai no pacote). Um arquivo que ja existe nunca e trocado.
$list.Add(@('mods/TOJIHook/vice/OStimGTA.ini', "$root\OStimGTA.ini"))

# Copias ajustadas de dois arquivos (os da pasta do jogo nao mudam).
$adjusted = "$root\target\ajustados"
New-Item -ItemType Directory -Force $adjusted | Out-Null
# A ViceHook.dll procura a DLL principal pelo nome antigo, num unico lugar (texto UTF-16).
$bytes = [IO.File]::ReadAllBytes("$ModsFolder\BBCVIHook\compat\ViceHook.dll")
$text = [Text.Encoding]::GetEncoding(28591).GetString($bytes)
$old = [Text.Encoding]::GetEncoding(28591).GetString([Text.Encoding]::Unicode.GetBytes("bbc_mods.dll`0"))
$at = $text.IndexOf($old, [StringComparison]::Ordinal)
if ($at -lt 0 -or $text.IndexOf($old, $at + 1, [StringComparison]::Ordinal) -ge 0) { throw 'ViceHook.dll diferente da esperada' }
$new = New-Object byte[] $old.Length
$name = [Text.Encoding]::Unicode.GetBytes('TOJI.dll'); [Array]::Copy($name, $new, $name.Length)
[Array]::Copy($new, 0, $bytes, $at, $new.Length)
# E a pasta dela: o texto (UTF-16) e o tamanho dele (9 letras -> 8), usado em quatro lugares do codigo
# (mov r8d,9 / lea rdx,[texto]).
if ((Get-FileHash "$ModsFolder\BBCVIHook\compat\ViceHook.dll").Hash -ne '3E7EA2E1E6EF781D65B6547EE8BAB2D0424A11CBCCA0DAB7B846006C07AC3963') { throw 'ViceHook.dll de outra versao: os pontos da pasta precisam ser conferidos' }
$at = 2282272
if ([Text.Encoding]::Unicode.GetString($bytes, $at, 20) -cne "BBCVIHook`0") { throw 'ViceHook.dll: nome da pasta fora do lugar' }
[Array]::Copy([Text.Encoding]::Unicode.GetBytes("TOJIHook`0`0"), 0, $bytes, $at, 20)
foreach ($place in 91474, 97672, 774035, 1034668) {
  $code = ($bytes[$place..($place + 8)] | ForEach-Object { $_.ToString('x2') }) -join ''
  $textRva = $place + 0xC00 + 13 + [BitConverter]::ToInt32($bytes, $place + 9)
  if ($code -ne '41b809000000488d15' -or $textRva -ne 0x22E920) { throw "ViceHook.dll: codigo inesperado em $place" }
  $bytes[$place + 2] = 8
}
[IO.File]::WriteAllBytes("$adjusted\ViceHook.dll", $bytes)
# As escolhas do Body Studio, sem apontar para presets que nao vao no pacote.
$choices = [IO.File]::ReadAllText("$ModsFolder\body_studio\assignments.json") | ConvertFrom-Json
foreach ($pair in @(@('characters', 'presets'), @('face_presets', 'face_presets'))) {
  foreach ($who in $choices.($pair[0]).PSObject.Properties) {
    if ($who.Value -and -not (Test-Path "$ModsFolder\body_studio\$($pair[1])\$($who.Value).json")) { "sem o preset '$($who.Value)': $($who.Name) fica sem escolha"; $who.Value = '' }
  }
}
[IO.File]::WriteAllText("$adjusted\assignments.json", ($choices | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding($false)))
$replace = @{ 'mods/TOJIHook/compat/ViceHook.dll' = "$adjusted\ViceHook.dll"; 'mods/body_studio/assignments.json' = "$adjusted\assignments.json" }

$folders = New-Object 'Collections.Generic.List[string]'
foreach ($part in 'BBCVIHook', 'body_studio', 'intimacy', 'lucia_emotes') {
  $base = "$ModsFolder\$part"
  foreach ($f in Get-ChildItem $base -Recurse -Force) {
    $to = ("mods/$($part -replace '^BBCVIHook$', 'TOJIHook')" + $f.FullName.Substring($base.Length)).Replace('\', '/')
    if ($f.PSIsContainer) { if (-not (Get-ChildItem $f.FullName -Force | Select-Object -First 1)) { if ($to -ne 'mods/TOJIHook/vice') { $folders.Add("$to/") } }; continue }
    if ($f.Extension -eq '.log') { continue }
    $from = if ($replace.ContainsKey($to)) { $replace[$to] } else { $f.FullName }
    $list.Add(@($to, $from))
  }
}
$memory = New-Object IO.MemoryStream
$zip = New-Object IO.Compression.ZipArchive($memory, [IO.Compression.ZipArchiveMode]::Create, $true)
$info = $zip.CreateEntry('toji-pacote.json').Open()
$bytes = [Text.Encoding]::UTF8.GetBytes((@{ version = $Version } | ConvertTo-Json -Compress))
$info.Write($bytes, 0, $bytes.Length); $info.Dispose()
foreach ($name in $folders) { $null = $zip.CreateEntry($name) }
foreach ($item in $list) {
  $to = $zip.CreateEntry($item[0], [IO.Compression.CompressionLevel]::Optimal).Open()
  $from = [IO.File]::OpenRead($item[1])
  $from.CopyTo($to); $from.Dispose(); $to.Dispose()
}
$zip.Dispose()

$out = [IO.File]::Create($OutFile)
$exe = [IO.File]::OpenRead($program); $exe.CopyTo($out); $exe.Dispose()
$memory.Position = 0; $memory.CopyTo($out); $out.Dispose()
"{0} arquivos e {4} pastas vazias, versao {1}, {2:N1} MB, SHA-256 {3}" -f $list.Count, $Version, ((Get-Item $OutFile).Length / 1MB), (Get-FileHash $OutFile).Hash, $folders.Count
