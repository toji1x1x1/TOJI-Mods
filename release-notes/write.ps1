# Writes the page of a release: release-notes/<version>.md, then what is the same for all, then the SHA-256 of its files.
param([Parameter(Mandatory)][string]$Version, [Parameter(Mandatory)][string]$Folder, [string]$OutFile = 'notes.md')
$ErrorActionPreference = 'Stop'
$own = Join-Path $PSScriptRoot "$Version.md"
if (-not (Test-Path $own)) { throw "release-notes/$Version.md is missing: write what was added and fixed" }
$exe = "TOJI-Installer-$Version.exe"
$zip = "TOJI-Mods-$Version-dll-only.zip"
$text = @(
    "**Download ``$exe`` and run it** with the game and Tequila closed. See the [installation guide](https://github.com/toji1x1x1/TOJI-Mods#installation)."
    ''
    [IO.File]::ReadAllText($own).Trim()
    ''
    '## Files'
    ''
    'OStimGTA is not included. It is a separate, optional mod: the README explains how to add it. The .zip has only TOJI.dll, for installing by hand.'
    ''
    'SHA-256:'
    foreach ($name in $exe, $zip) { "- ``$name``: ``$((Get-FileHash (Join-Path $Folder $name)).Hash)``" }
) -join "`n"
[IO.File]::WriteAllText([IO.Path]::GetFullPath((Join-Path (Get-Location) $OutFile)), "$text`n")
