# Build a portable local Windows folder with the installed FFmpeg tools.
[CmdletBinding()]
param(
    [string]$Destination = (Join-Path $PSScriptRoot 'target\MimiClip-Windows'),
    [switch]$Test
)
$ErrorActionPreference = 'Stop'
$Destination = [IO.Path]::GetFullPath($Destination)
Push-Location $PSScriptRoot
try {
    $ffmpeg = (Get-Command ffmpeg.exe -CommandType Application | Select-Object -First 1).Source
    $ffprobe = (Get-Command ffprobe.exe -CommandType Application | Select-Object -First 1).Source
    $filters = & $ffmpeg -hide_banner -filters 2>&1 | Out-String
    if ($filters -notmatch '\bgfxcapture\b') { throw 'Use a full FFmpeg build with the gfxcapture video source.' }
    if ($Test) {
        cargo test --release --locked
        if ($LASTEXITCODE -ne 0) { throw 'Tests failed' }
    }
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
    $metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    $exe = Join-Path $metadata.target_directory 'release\mimiclip.exe'
    $licenses = Join-Path $Destination 'Licenses'
    New-Item -ItemType Directory -Force -Path $Destination, $licenses | Out-Null
    Copy-Item -LiteralPath $exe -Destination (Join-Path $Destination 'MimiClip.exe')
    Copy-Item -LiteralPath $ffmpeg, $ffprobe, 'WINDOWS.md' -Destination $Destination
    Copy-Item -LiteralPath 'LICENSE', 'assets\fonts\Inter-OFL.txt', 'assets\fonts\JetBrainsMono-OFL.txt' -Destination $licenses
    $distribution = Split-Path (Split-Path $ffmpeg)
    foreach ($name in 'LICENSE', 'README.txt') {
        $path = Join-Path $distribution $name
        if (Test-Path -LiteralPath $path -PathType Leaf) {
            Copy-Item -LiteralPath $path -Destination (Join-Path $licenses "FFmpeg-$name")
        }
    }
    Write-Output "Ready to launch from $Destination\MimiClip.exe"
} finally {
    Pop-Location
}
