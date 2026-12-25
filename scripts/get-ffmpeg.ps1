# Downloads the FFmpeg build that ShadowCut uses into third_party/ffmpeg, checks it
# and prepares it. Does nothing if it is already there.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

# Builds of the last day of a month stay available for about two years.
$release = 'autobuild-2026-11-30-12-45'
$name = 'ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1'
$checksum = '6a8af335105d39a89a4314b03d913e5e2d37a54301ba3c88e9d4a02b04fdced7'

$folder = Join-Path (Split-Path $PSScriptRoot) 'third_party'
if (Test-Path "$folder\ffmpeg") {
    'FFmpeg is already there.'
    return
}
New-Item -ItemType Directory -Force $folder | Out-Null
$archive = Join-Path $folder "$name.zip"
Invoke-WebRequest -UseBasicParsing -OutFile $archive `
    "https://github.com/BtbN/FFmpeg-Builds/releases/download/$release/$name.zip"
if ((Get-FileHash $archive -Algorithm SHA256).Hash -ne $checksum) {
    Remove-Item $archive
    throw 'The download of FFmpeg has the wrong checksum.'
}
Expand-Archive $archive $folder
Remove-Item $archive
Move-Item "$folder\$name" "$folder\ffmpeg"

& "$PSScriptRoot\prepare-ffmpeg.ps1"
