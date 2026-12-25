[CmdletBinding()]
param(
    [string]$Destination = (Join-Path $PSScriptRoot 'target\MimiClip-Windows'),
    [string]$NvencArchive,
    [switch]$Test
)
$ErrorActionPreference = 'Stop'
$Destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
if ($NvencArchive) {
    $NvencArchive = (Resolve-Path -LiteralPath $NvencArchive).Path
    $expected = '49B28C5F16ADDD40239A66949973458769B7056FB7752C30AC0D53389D09A552'
    if ((Get-FileHash -LiteralPath $NvencArchive -Algorithm SHA256).Hash -ne $expected) {
        throw 'Expected the WinGet Gyan.FFmpeg 8.1.1 full x64 build archive.'
    }
}
$savedFlags = $env:CARGO_ENCODED_RUSTFLAGS
$savedCl = $env:CL
Push-Location $PSScriptRoot
try {
    $ffmpeg = (Get-Command ffmpeg.exe -CommandType Application | Select-Object -First 1).Source
    $ffprobe = (Get-Command ffprobe.exe -CommandType Application | Select-Object -First 1).Source
    $filters = & $ffmpeg -hide_banner -filters 2>&1 | Out-String
    if ($filters -notmatch '\bgfxcapture\b') { throw 'Use a full FFmpeg build with the gfxcapture video source.' }
    $metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed.' }
    $flags = @()
    if ($savedFlags) { $flags += $savedFlags }
    elseif ($env:RUSTFLAGS) { $flags += $env:RUSTFLAGS.Trim() -split '\s+' }
    $trims = @()
    if ($savedCl) { $trims += $savedCl }
    $folders = New-Object -ComObject Scripting.FileSystemObject
    $roots = @($env:USERPROFILE, $env:CARGO_HOME, $PSScriptRoot, $metadata.target_directory)
    foreach ($root in $roots) {
        if (!$root) { continue }
        $flags += "--remap-path-prefix=$root=/build"
        $trims += "`"/d1trimfile:$root`""
        if ($folders.FolderExists($root)) { $trims += "`"/d1trimfile:$($folders.GetFolder($root).ShortPath)`"" }
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    $env:CL = $trims -join ' '
    if ($Test) {
        cargo test --release --locked -- --test-threads=1
        if ($LASTEXITCODE -ne 0) { throw 'Tests failed' }
    }
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
    $exe = Join-Path $metadata.target_directory 'release\mimiclip.exe'
    $licenses = Join-Path $Destination 'Licenses'
    New-Item -ItemType Directory -Force -Path $Destination, $licenses | Out-Null
    Copy-Item -LiteralPath $exe -Destination (Join-Path $Destination 'MimiClip.exe')
    Copy-Item -LiteralPath $ffmpeg, $ffprobe, 'WINDOWS.md', 'packaging\MimiClip-Quick-Start.txt' -Destination $Destination
    Copy-Item -LiteralPath 'LICENSE', 'assets\fonts\Inter-OFL.txt', 'assets\fonts\JetBrainsMono-OFL.txt' -Destination $licenses
    $distribution = Split-Path (Split-Path $ffmpeg)
    foreach ($name in 'LICENSE', 'README.txt') {
        $path = Join-Path $distribution $name
        if (Test-Path -LiteralPath $path -PathType Leaf) {
            Copy-Item -LiteralPath $path -Destination (Join-Path $licenses "FFmpeg-$name")
        }
    }
    if ($NvencArchive) {
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip = [System.IO.Compression.ZipFile]::OpenRead($NvencArchive)
        try {
            $prefix = 'ffmpeg-8.1.1-full_build/'
            $files = @{
                'bin/ffmpeg.exe' = (Join-Path $Destination 'ffmpeg-nvenc.exe')
                'LICENSE' = (Join-Path $licenses 'FFmpeg-NVENC-LICENSE')
                'README.txt' = (Join-Path $licenses 'FFmpeg-NVENC-README.txt')
            }
            foreach ($entry in $files.Keys) {
                $source = $zip.GetEntry($prefix + $entry)
                if (!$source) { throw "Missing compatibility package entry $entry" }
                [System.IO.Compression.ZipFileExtensions]::ExtractToFile($source, $files[$entry], $true)
            }
        } finally {
            $zip.Dispose()
        }
    } elseif (!(Test-Path -LiteralPath (Join-Path $Destination 'ffmpeg-nvenc.exe'))) {
        Write-Warning 'This build omits the Pascal driver compatibility helper. See WINDOWS.md for the -NvencArchive option.'
    }
    Write-Output "Ready to launch from $Destination\MimiClip.exe"
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $savedFlags
    $env:CL = $savedCl
    Pop-Location
}
