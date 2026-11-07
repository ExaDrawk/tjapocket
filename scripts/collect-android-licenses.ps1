<#
.SYNOPSIS
Turns a resolved :app dependency report into the committed Android license
inventory used by :app:verifyLicenseAssets.

The report is generated once per dependency change with
    gradle -q :app:dependencies --configuration releaseRuntimeClasspath
and the resulting TSV is reviewed by hand. The module license column is the
authoritative record; the Gradle task only re-checks that every resolved module
still appears with the recorded version and license.

    powershell -File scripts/collect-android-licenses.ps1 [-Report <path>] [-Check]
#>
[CmdletBinding()]
param(
    [string]$RepositoryRoot,
    [string]$Report = 'gradle-deps-release.txt',
    [string]$Inventory = 'app/src/main/assets/licenses/android-libraries.tsv',
    [switch]$Check
)

$ErrorActionPreference = 'Stop'

# PowerShell 5.1 writes a BOM with -Encoding UTF8, which would become part of
# the first field the Gradle gate reads back.
function Write-Utf8 {
    param([string]$Path, [string[]]$Lines)
    $text = if ($Lines.Count -eq 0) { '' } else { ($Lines -join "`n") + "`n" }
    [System.IO.File]::WriteAllText($Path, $text, (New-Object System.Text.UTF8Encoding($false)))
}

if (-not $RepositoryRoot) {
    $scriptDirectory = if ($PSScriptRoot) { $PSScriptRoot } else { Split-Path -Parent $MyInvocation.MyCommand.Definition }
    $RepositoryRoot = (Resolve-Path (Join-Path $scriptDirectory '..')).Path
}

# License of each third-party Android module in the release APK, by group.
# androidx and the Kotlin/JetBrains libraries are Apache-2.0; the Google
# play-services families are proprietary Google SDKs described by
# google-mobile-ads-sdk.txt.
$licenseByGroup = [ordered]@{
    'androidx.*'                 = 'Apache-2.0'
    'org.jetbrains'              = 'Apache-2.0'
    'org.jetbrains.*'            = 'Apache-2.0'
    'org.jetbrains.kotlin.*'     = 'Apache-2.0'
    'org.jetbrains.kotlinx.*'    = 'Apache-2.0'
    'com.google.guava'           = 'Apache-2.0'
    'com.google.code.findbugs'   = 'Apache-2.0'
    'org.checkerframework'       = 'MIT'
    'com.google.errorprone'      = 'Apache-2.0'
    'com.google.j2objc'          = 'Apache-2.0'
    'com.google.android.gms'     = 'Google-Mobile-Ads-SDK-Terms'
    'com.google.android.ump'     = 'Google-Mobile-Ads-SDK-Terms'
    'com.google.android.play'    = 'Google-Mobile-Ads-SDK-Terms'
    'com.unity3d.ads-mediation' = 'Unity-LevelPlay-SDK-Terms'
    'com.unity3d.ads'           = 'Unity-Ads-SDK-Terms'
    'com.unity3d.coherence'     = 'Unity-Ads-SDK-Terms'
    'com.squareup.okhttp3'      = 'Apache-2.0'
    'com.squareup.okio'         = 'Apache-2.0'
    'com.google.protobuf'       = 'Apache-2.0'
    'com.google.flatbuffers'    = 'Apache-2.0'
    'org.chromium.net'          = 'Google-Mobile-Ads-SDK-Terms'
}

# Groups whose notice lives in google-mobile-ads-sdk.txt rather than in a
# general Apache-2.0 attribution.
$proprietaryGroups = @('com.google.android.gms', 'com.google.android.ump', 'com.google.android.play')

function Resolve-License {
    param([string]$Group)
    if ($proprietaryGroups -contains $Group) { return 'Google-Mobile-Ads-SDK-Terms' }
    if ($Group -like 'androidx.*') { return 'Apache-2.0' }
    foreach ($pattern in $licenseByGroup.Keys) {
        if ($Group -like $pattern) { return $licenseByGroup[$pattern] }
    }
    return ''
}

$reportPath = Join-Path $RepositoryRoot $Report
$lines = Get-Content -LiteralPath $reportPath

$modules = [ordered]@{}
foreach ($line in $lines) {
    # Dynamic version ranges such as "[9.7.0,10.0.0)" resolve via the "-> x.y.z"
    # upgrade clause handled below, so allow a leading bracket here too.
    $match = [regex]::Match($line, '^[| ]*[+\\]---\s+([A-Za-z0-9_.\-]+):([A-Za-z0-9_.\-]+):(\[?[0-9][^\s()]*)')
    if (-not $match.Success) { continue }
    $group = $match.Groups[1].Value
    $artifact = $match.Groups[2].Value
    $version = $match.Groups[3].Value
    # "1.0.0 -> 2.0.0" means Gradle upgraded the requested version.
    $upgrade = [regex]::Match($line, '^[| ]*[+\\]---\s+\S+:\S+:\S+\s+->\s+([0-9][^\s()]*)')
    if ($upgrade.Success) { $version = $upgrade.Groups[1].Value }
    if ($line -match '\(\*\)\s*$' -or $line -match '\(c\)\s*$') { continue }
    $modules["$group`:$artifact"] = [pscustomobject]@{
        Module  = "$group`:$artifact"
        Version = $version
        License = Resolve-License -Group $group
    }
}

$unknown = @($modules.Values | Where-Object { -not $_.License })
if ($unknown.Count) {
    $unknown | ForEach-Object { Write-Error "no recorded license for $($_.Module):$($_.Version)" }
    throw 'add the missing group to licenseByGroup before committing the inventory'
}

$target = Join-Path $RepositoryRoot $Inventory
$rows = $modules.Values | Sort-Object Module | ForEach-Object { "$($_.Module)`t$($_.Version)`t$($_.License)" }

if ($Check) {
    $recorded = @{}
    foreach ($row in Get-Content -LiteralPath $target) {
        $parts = $row -split "`t"
        if ($parts.Count -ge 3 -and -not $row.StartsWith('#')) { $recorded[$parts[0]] = "$($parts[1])`t$($parts[2])" }
    }
    $drift = [System.Collections.Generic.List[string]]::new()
    foreach ($module in $modules.Values) {
        if (-not $recorded.ContainsKey($module.Module)) { $drift.Add("not recorded: $($module.Module):$($module.Version)") }
        elseif ($recorded[$module.Module] -ne "$($module.Version)`t$($module.License)") { $drift.Add("version/license changed: $($module.Module)") }
    }
    foreach ($name in $recorded.Keys) {
        if (-not $modules.Contains($name)) { $drift.Add("no longer resolved: $name") }
    }
    if ($drift.Count) {
        $drift | ForEach-Object { Write-Error $_ }
        throw 'app/src/main/assets/licenses/android-libraries.tsv is out of date'
    }
    Write-Output "checked=$($modules.Count) modules"
    exit 0
}

$header = "# group:artifact`tresolved version`tlicense"
Write-Utf8 -Path $target -Lines (@($header) + $rows)
Write-Output "modules=$($modules.Count) -> $Inventory"
