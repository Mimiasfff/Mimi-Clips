[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$NvencArchive,
    [string]$MakeNSIS = 'makensis.exe',
    [string]$OutputDirectory = (Join-Path $PSScriptRoot 'target\release-assets'),
    [switch]$Test
)
$ErrorActionPreference = 'Stop'
[AppContext]::SetSwitch('Switch.System.IO.Compression.ZipFile.UseBackslash', $false)
$OutputDirectory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
$NvencArchive = (Resolve-Path -LiteralPath $NvencArchive).Path
$compiler = (Get-Command $MakeNSIS -CommandType Application | Select-Object -First 1).Source
Push-Location $PSScriptRoot
try {
    $changes = git status --porcelain
    if ($LASTEXITCODE -ne 0 -or $changes) { throw 'Package a clean commit so the bundled source matches the binary.' }
    $meta = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed.' }
    $version = $meta.packages[0].version
    if ($version -notmatch '^(\d+\.\d+\.\d+)(-beta\.\d+)?$') { throw 'Setup requires a version such as 1.2.3 or 1.2.3-beta.1.' }
    $numbers = $Matches[1]
    $name = "MimiClip-$version-Windows-x64"
    $staging = Join-Path $meta.target_directory ("package-" + [guid]::NewGuid().ToString('N'))
    $payload = Join-Path $staging $name
    $setup = Join-Path $OutputDirectory "$name-Setup.exe"
    $portable = Join-Path $OutputDirectory "$name-Portable.zip"
    $sums = Join-Path $OutputDirectory 'SHA256SUMS.txt'
    foreach ($path in $setup,$portable,$sums) {
        if (Test-Path -LiteralPath $path) { throw "Output file already exists: $path" }
    }
    & .\build-windows.ps1 -Destination $payload -NvencArchive $NvencArchive -Test:$Test
    $program = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$payload\MimiClip.exe"))
    foreach ($private in $env:USERPROFILE,$PSScriptRoot) {
        if ($program.IndexOf($private, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "MimiClip.exe contains a path from this PC: $private" }
    }
    foreach ($notice in 'FFmpeg-README.txt','FFmpeg-LICENSE','FFmpeg-NVENC-README.txt','FFmpeg-NVENC-LICENSE') {
        if (!(Test-Path -LiteralPath "$payload\Licenses\$notice")) { throw "Missing distribution file: $notice" }
    }
    git archive --format=zip "--prefix=Mimi-Clips-$version/" "--output=$payload\Licenses\MimiClip-Source.zip" HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Source archive failed.' }
    $size = [math]::Ceiling((Get-ChildItem $payload -Recurse -File | Measure-Object Length -Sum).Sum / 1KB)
    New-Item -ItemType Directory -Force -Path $OutputDirectory | Out-Null
    & $compiler /V2 "/DVERSION=$version" "/DNUMBERS=$numbers" "/DSIZE_KB=$size" "/DPAYLOAD=$payload" "/DOUTPUT=$setup" 'packaging\MimiClip-Setup.nsi'
    if ($LASTEXITCODE -ne 0) { throw 'NSIS packaging failed.' }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [System.IO.Compression.ZipFile]::CreateFromDirectory($payload, $portable, [System.IO.Compression.CompressionLevel]::Optimal, $true)
    $lines = Get-FileHash -LiteralPath $setup,$portable -Algorithm SHA256 | ForEach-Object {
        '{0}  {1}' -f $_.Hash.ToLowerInvariant(), [IO.Path]::GetFileName($_.Path)
    }
    [IO.File]::WriteAllText($sums, ($lines -join "`n") + "`n")
    Write-Output "Release assets saved in $OutputDirectory"
} finally {
    Pop-Location
}
