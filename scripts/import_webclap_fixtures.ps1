param(
    # Keep this parameter explicit: Windows PowerShell 5 reads BOM-less UTF-8
    # source files using the active ANSI code page, so a Japanese default path
    # would not be portable. Example:
    #   .\scripts\import_webclap_fixtures.ps1 -Source 'E:\<local-path>\target\webclap'
    [Parameter(Mandatory = $true)]
    [string]$Source,
    [Parameter(Mandatory = $false)]
    [string]$Destination = (Join-Path $PSScriptRoot '..\tests\fixtures\webclap')
)

$ErrorActionPreference = 'Stop'
$sourcePath = (Resolve-Path -LiteralPath $Source).Path
$workspacePath = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$destinationPath = [System.IO.Path]::GetFullPath($Destination)

if (-not $destinationPath.StartsWith($workspacePath + [System.IO.Path]::DirectorySeparatorChar, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "Destination must be inside the workspace: $destinationPath"
}

$bundles = @(Get-ChildItem -LiteralPath $sourcePath -Directory -Filter '*.wclap' | Sort-Object Name)
if ($bundles.Count -ne 24) {
    throw "Expected exactly 24 expanded .wclap directories, found $($bundles.Count)"
}

New-Item -ItemType Directory -Path $destinationPath -Force | Out-Null
$expectedNames = @($bundles.Name)
Get-ChildItem -LiteralPath $destinationPath -Directory -Filter '*.wclap' | ForEach-Object {
    if ($expectedNames -notcontains $_.Name) {
        Remove-Item -LiteralPath $_.FullName -Recurse -Force
    }
}

foreach ($bundle in $bundles) {
    $target = Join-Path $destinationPath $bundle.Name
    if (Test-Path -LiteralPath $target) {
        Remove-Item -LiteralPath $target -Recurse -Force
    }
    Copy-Item -LiteralPath $bundle.FullName -Destination $target -Recurse
}

$files = @(Get-ChildItem -LiteralPath $destinationPath -File -Recurse | Sort-Object FullName | ForEach-Object {
    $relative = $_.FullName.Substring($destinationPath.TrimEnd('\').Length + 1).Replace('\', '/')
    [ordered]@{
        path = $relative
        bytes = $_.Length
        sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    }
})

$manifests = @($bundles | ForEach-Object {
    $manifest = Get-Content -LiteralPath (Join-Path $_.FullName 'plugin.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($manifest.manifest_version -ne 1 -or $manifest.license -ne 'MIT') {
        throw "Unexpected manifest/license in $($_.Name)"
    }
    [ordered]@{
        bundle = $_.Name
        id = $manifest.id
        version = $manifest.version
        license = $manifest.license
        has_ui = [bool]$manifest.has_ui
    }
})

$lock = [ordered]@{
    format = 'auralia-webclap-fixture-lock/v1'
    source = $sourcePath
    imported_utc = [DateTime]::UtcNow.ToString('O')
    bundle_count = $bundles.Count
    manifests = $manifests
    files = $files
}
$lock | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $destinationPath 'fixture-lock.json') -Encoding UTF8

$notice = @(
    '# WebCLAP fixture notice',
    '',
    'These test fixtures were copied from the locally supplied Z Audio WebCLAP build output.',
    'Every supplied manifest identifies the bundle license as MIT. The exact source path and',
    'SHA-256 for every copied file are recorded in `fixture-lock.json`.',
    '',
    'Only expanded `.wclap` directories are included. Duplicate `.tar.gz` archives are excluded.',
    '',
    'Bundles:'
)
$notice += $manifests | ForEach-Object { "- `$($_.bundle)` — `$($_.id)` $($_.version), $($_.license)" }
$notice -join "`n" | Set-Content -LiteralPath (Join-Path $destinationPath 'NOTICE.md') -Encoding UTF8

Write-Output "Imported $($bundles.Count) bundles and $($files.Count) files into $destinationPath"
