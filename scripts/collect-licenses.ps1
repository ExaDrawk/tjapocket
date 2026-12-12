<#
.SYNOPSIS
Rebuilds the generated Rust part of the in-app license inventory.

Every Rust crate that Cargo.lock resolves is read from the local Cargo registry.
The license text each crate ships is copied verbatim into
app/src/main/assets/licenses/texts/<family>.txt as a shared reference. Complete
per-package notices are collected by scripts/collect-package-notices.py.
Nothing is downloaded: the registry cache is the source.

Adding a dependency that introduces a new license family produces a new file that
manifest.tsv does not reference yet; :app:verifyLicenseAssets then fails until the
manifest and this script are updated together.

    powershell -File scripts/collect-licenses.ps1 [-Check]
#>
[CmdletBinding()]
param(
    [string]$RepositoryRoot,
    [switch]$Check
)

$ErrorActionPreference = 'Stop'

# PowerShell 5.1 writes a BOM with -Encoding UTF8, which would become part of the
# first field the app and the Gradle gate read back.
function Write-Utf8 {
    param([string]$Path, [string[]]$Lines)
    $text = if ($Lines.Count -eq 0) { '' } else { ($Lines -join "`n") + "`n" }
    [System.IO.File]::WriteAllText($Path, $text, (New-Object System.Text.UTF8Encoding($false)))
}

if (-not $RepositoryRoot) {
    $scriptDirectory = if ($PSScriptRoot) { $PSScriptRoot } else { Split-Path -Parent $MyInvocation.MyCommand.Definition }
    $RepositoryRoot = (Resolve-Path (Join-Path $scriptDirectory '..')).Path
}

$workspaceMembers = @(
    'tja-core', 'tja-skin', 'tja-render', 'tja-render-gpu', 'tja-audio',
    'tja-input', 'tja-library', 'tja-app', 'tja-lua', 'tja-video', 'difftest'
)

# License file name mapped to the id that app/src/main/assets/licenses/manifest.tsv lists.
$familyByFileName = @{
    'LICENSE-MIT'    = 'mit'
    'LICENSE-APACHE' = 'apache-2.0'
    'LICENSE-MPL'    = 'mpl-2.0'
    'LICENSE-BSD'    = 'bsd-3-clause'
    # encoding_rs ships the WHATWG BSD 3-clause text for the Encoding Standard data.
    'LICENSE-WHATWG' = 'bsd-3-clause'
    'LICENSE-UNICODE' = 'unicode-3.0'
    'LICENSE-ZLIB'   = 'zlib'
    'LICENSE-0BSD'   = '0bsd'
    'UNLICENSE'      = 'unlicense'
}

# Ordered phrases that identify a license text whose file has no convention name.
$familyByPhrase = [ordered]@{
    'Mozilla Public License Version 2.0'                                     = 'mpl-2.0'
    'BSD Zero Clause License'                                                = '0bsd'
    'free and unencumbered software released into the public domain'          = 'unlicense'
    'This software is provided ''as-is'''                                    = 'zlib'
    'UNICODE LICENSE V3'                                                     = 'unicode-3.0'
    'Redistribution and use in source and binary forms'                       = 'bsd-3-clause'
    'Permission is hereby granted, free of charge'                            = 'mit'
    'Licensed under the Apache License, Version 2.0'                          = 'apache-2.0'
    # The full Apache text title-cased as "Apache License" (wgpu, range-alloc).
    'Apache License'                                                        = 'apache-2.0'
    # libloading declares ISC; its LICENSE is the ISC text.
    'Permission to use, copy, modify, and/or distribute this software'        = 'isc'
}

# "See LICENSE-<name> in the repository" pointer files that are not a license text.
$pointerPhrases = @(
    'is dual-licensed under',
    'This project is licensed under either of'
)

function Get-FamilyId {
    param([string]$FileName, [string]$Text)
    # Convention names survive a suffix: miniz_oxide ships LICENSE-MIT.md.
    $normalized = ($FileName -replace '\.[A-Za-z0-9]+$', '').ToUpperInvariant()
    foreach ($name in $familyByFileName.Keys) {
        if ($normalized -eq $name.ToUpperInvariant()) { return $familyByFileName[$name] }
    }
    foreach ($phrase in $familyByPhrase.Keys) {
        if ($Text.Contains($phrase)) { return $familyByPhrase[$phrase] }
    }
    return $null
}

# Crates whose published package omits a license file still declare the license
# in Cargo.toml; the declared SPDX expression decides the family they appear in.
function Get-DeclaredFamilies {
    param([string]$Expression)
    $ids = [System.Collections.Generic.List[string]]::new()
    foreach ($token in ($Expression -split '[/()]| OR | AND ')) {
        switch ($token.Trim()) {
            'MIT'           { if (-not $ids.Contains('mit')) { $ids.Add('mit') } }
            'Apache-2.0'    { if (-not $ids.Contains('apache-2.0')) { $ids.Add('apache-2.0') } }
            'MPL-2.0'       { if (-not $ids.Contains('mpl-2.0')) { $ids.Add('mpl-2.0') } }
            'BSD-3-Clause'  { if (-not $ids.Contains('bsd-3-clause')) { $ids.Add('bsd-3-clause') } }
            'Zlib'          { if (-not $ids.Contains('zlib')) { $ids.Add('zlib') } }
            'Unlicense'     { if (-not $ids.Contains('unlicense')) { $ids.Add('unlicense') } }
            'Unicode-3.0'   { if (-not $ids.Contains('unicode-3.0')) { $ids.Add('unicode-3.0') } }
            '0BSD'          { if (-not $ids.Contains('0bsd')) { $ids.Add('0bsd') } }
            'CC0-1.0'       { if (-not $ids.Contains('cc0-1.0')) { $ids.Add('cc0-1.0') } }
            'ISC'           { if (-not $ids.Contains('isc')) { $ids.Add('isc') } }
        }
    }
    return $ids
}

function Get-CargoLockCrates {
    param([string]$Path)
    $text = Get-Content -LiteralPath $Path -Raw
    $crates = [System.Collections.Generic.List[object]]::new()
    foreach ($block in [regex]::Matches($text, '(?ms)^\[\[package\]\]\s*(.*?)(?=^\[\[|\z)')) {
        $body = $block.Groups[1].Value
        $name = [regex]::Match($body, '(?m)^name\s*=\s*"(.*?)"').Groups[1].Value
        if (-not $name) { continue }
        $crates.Add([pscustomobject]@{
            Name    = $name
            Version = [regex]::Match($body, '(?m)^version\s*=\s*"(.*?)"').Groups[1].Value
            Source  = [regex]::Match($body, '(?m)^source\s*=\s*"(.*?)"').Groups[1].Value
        })
    }
    return $crates
}

function Get-CrateDirectory {
    param([string]$Name, [string]$Version)
    $registry = Join-Path $env:USERPROFILE '.cargo/registry/src'
    foreach ($index in Get-ChildItem -LiteralPath $registry -Directory -ErrorAction SilentlyContinue) {
        $candidate = Join-Path $index.FullName "$Name-$Version"
        if (Test-Path -LiteralPath $candidate) { return $candidate }
    }
    return $null
}

function Get-LicenseFiles {
    param([string]$Directory)
    if (-not $Directory) { return @() }
    return @(Get-ChildItem -LiteralPath $Directory -File -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match '(?i)^(LICEN[CS]E|COPYING|UNLICENSE|NOTICE)([-._].*)?$' } |
        Sort-Object Name)
}

function Get-DeclaredValue {
    param([string]$Directory, [string]$Key)
    $path = Join-Path $Directory 'Cargo.toml'
    if (-not (Test-Path -LiteralPath $path)) { return '' }
    $match = [regex]::Match((Get-Content -LiteralPath $path -Raw), "(?m)^$Key\s*=\s*""([^""]*)""")
    if ($match.Success -and $match.Groups[1].Value) { return $match.Groups[1].Value }
    return ''
}

function Get-CopyrightLine {
    param([System.IO.FileInfo[]]$Files)
    $notices = [System.Collections.Generic.List[string]]::new()
    foreach ($file in $Files) {
        $text = Get-Content -LiteralPath $file.FullName -Raw -Encoding UTF8
        foreach ($match in [regex]::Matches($text, '(?im)^\s*(?:[*/#;]+\s*)?Copyright\s+(?:\([cC]\)\s*)?(?:\p{So}\s*)?[0-9]{4}[^\r\n]*')) {
            $notice = ($match.Value -replace '\s+', ' ').Trim()
            if (-not $notices.Contains($notice)) { $notices.Add($notice) }
        }
    }
    return $notices -join ' | '
}

$lockPath = Join-Path $RepositoryRoot 'rust/Cargo.lock'
$outputRoot = Join-Path $RepositoryRoot 'app/src/main/assets/licenses'
$textRoot = Join-Path $outputRoot 'texts'

$crates = Get-CargoLockCrates -Path $lockPath |
    Where-Object { $_.Name -notin $workspaceMembers -and $_.Source } |
    Sort-Object Name, Version

$inventory = [System.Collections.Generic.List[object]]::new()
$problems = [System.Collections.Generic.List[string]]::new()
$familyOrder = [System.Collections.Generic.List[string]]::new()
$shippedText = [ordered]@{}

foreach ($crate in $crates) {
    $directory = Get-CrateDirectory -Name $crate.Name -Version $crate.Version
    if (-not $directory) {
        $problems.Add("$($crate.Name) $($crate.Version): crate source is not in the local Cargo registry")
        continue
    }
    $files = Get-LicenseFiles -Directory $directory
    $ids = [System.Collections.Generic.List[string]]::new()
    foreach ($file in $files) {
        $content = (Get-Content -LiteralPath $file.FullName -Raw -Encoding UTF8) -replace "`r`n", "`n"
        $id = Get-FamilyId -FileName $file.Name -Text $content
        if (-not $id) {
            # A pointer file names where the repository keeps the license texts.
            if (-not ($pointerPhrases | Where-Object { $content.Contains($_) })) {
                $problems.Add("$($crate.Name) $($crate.Version): $($file.Name) matches no known license family")
            }
            continue
        }
        if (-not $shippedText.Contains($id)) { $shippedText[$id] = $content.TrimEnd("`n") }
        if (-not $ids.Contains($id)) { $ids.Add($id) }
    }
    $declared = Get-DeclaredValue -Directory $directory -Key 'license'
    if ($ids.Count -eq 0) {
        foreach ($id in Get-DeclaredFamilies -Expression $declared) {
            if (-not $ids.Contains($id)) { $ids.Add($id) }
        }
    }
    if ($ids.Count -eq 0) {
        $problems.Add("$($crate.Name) $($crate.Version): no license file and no usable declaration ('$declared')")
        continue
    }
    foreach ($id in $ids) { if (-not $familyOrder.Contains($id)) { $familyOrder.Add($id) } }
    $inventory.Add([pscustomobject]@{
        Name       = $crate.Name
        Version    = $crate.Version
        Families   = ($ids | Sort-Object) -join ','
        License    = $declared
        Repository = if (Get-DeclaredValue -Directory $directory -Key 'repository') { Get-DeclaredValue -Directory $directory -Key 'repository' } else { Get-DeclaredValue -Directory $directory -Key 'homepage' }
        Copyright  = Get-CopyrightLine -Files $files
    })
}
$familyOrder = [System.Collections.Generic.List[string]]($familyOrder | Sort-Object)

# A family whose published packages carry no text (Symphonia ships MPL-2.0 only
# in its repository) needs a reviewed text file placed here by hand first.
$missingText = [System.Collections.Generic.List[string]]::new()
foreach ($id in $familyOrder) {
    if ($shippedText.Contains($id)) { continue }
    if (-not (Test-Path -LiteralPath (Join-Path $textRoot "$id.txt"))) { $missingText.Add($id) }
}

$rows = $inventory | ForEach-Object {
    "$($_.Name)`t$($_.Version)`t$($_.Families)`t$($_.License)`t$($_.Repository)`t$($_.Copyright)"
}
if ($problems.Count -or $missingText.Count) {
    throw ('Incomplete Rust license inventory: ' + (($problems + $missingText) -join '; '))
}

if ($Check) {
    $recorded = [System.IO.File]::ReadAllText((Join-Path $outputRoot 'rust-crates.tsv')) -replace "`r`n", "`n"
    if ($recorded -ne (($rows -join "`n") + "`n")) { throw 'rust-crates.tsv is out of date; regenerate and review it' }
    foreach ($id in $familyOrder) {
        if (-not (Test-Path -LiteralPath (Join-Path $textRoot "$id.txt"))) { throw "missing license text: texts/$id.txt" }
    }
    foreach ($item in $problems) { Write-Error $item }
    foreach ($item in $missingText) { Write-Error "texts/$item.txt: no crate ships this text and the file is absent" }
    if ($problems.Count -or $missingText.Count) { throw 'the Rust license inventory is incomplete' }
    Write-Output "checked=$($familyOrder.Count) texts, $($inventory.Count) crates"
    exit 0
}

New-Item -ItemType Directory -Force -Path $textRoot | Out-Null
$added = [System.Collections.Generic.List[string]]::new()
foreach ($id in $familyOrder) {
    $target = Join-Path $textRoot "$id.txt"
    if (Test-Path -LiteralPath $target) { continue }
    # First copy is the verbatim text the crates themselves publish; once
    # reviewed it stays under version control.
    Write-Utf8 -Path $target -Lines @($shippedText[$id])
    $added.Add("texts/$id.txt")
}
Write-Utf8 -Path (Join-Path $outputRoot 'rust-crates.tsv') -Lines @($rows)

Write-Output "families=$($familyOrder.Count) crates=$($inventory.Count)"
foreach ($path in $added) { Write-Output "  added $path" }
foreach ($item in $missingText) { Write-Output "  NO TEXT SOURCE $item" }
foreach ($item in $problems) { Write-Output "  PROBLEM $item" }

