# Builds ShadowCut and the files of a release in releases/: ShadowCut-<version>-Setup.exe,
# ShadowCut-<version>-Portable.zip and SHA256SUMS.txt.
$ErrorActionPreference = 'Stop'

$root = Split-Path $PSScriptRoot
$ffmpeg = Join-Path $root 'third_party\ffmpeg'
$output = Join-Path $root 'releases'
$stage = Join-Path $root 'target\package'
$platform = 'x86_64-pc-windows-msvc'
$programs = @{ 'shadowcut.exe' = 'ShadowCut.exe'; 'shadowcut-service.exe' = 'shadowcut-service.exe' }
$libraries = 'avcodec-63.dll', 'avformat-63.dll', 'avutil-61.dll', 'swresample-7.dll'
$version = (Select-String "$root\Cargo.toml" -Pattern '^version = "(.+)"' |
    Select-Object -First 1).Matches[0].Groups[1].Value

$compiler = @(
    (Get-Command iscc -ErrorAction SilentlyContinue).Source
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $compiler) { throw 'Inno Setup 6 was not found: https://jrsoftware.org/isinfo.php' }

# Error messages contain the paths of source files. This keeps the name of the user
# and the folders of this computer out of the programs. The last match counts.
$remap = "'--remap-path-prefix=$env:USERPROFILE=~', '--remap-path-prefix=$root=ShadowCut'"
Push-Location $root
try {
    cargo build --release --locked -p shadowcut -p shadowcut-service `
        --config "target.$platform.rustflags=[$remap]"
    if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
}
finally {
    Pop-Location
}

if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force "$stage\licenses", $output | Out-Null
foreach ($program in $programs.Keys) {
    $built = Join-Path $root "target\release\$program"
    $found = (Get-Item $built).VersionInfo.ProductVersion
    if ($found -ne $version) { throw "$program says $found, but Cargo.toml says $version." }
    Copy-Item $built (Join-Path $stage $programs[$program])
}
foreach ($library in $libraries) { Copy-Item "$ffmpeg\bin\$library" $stage }
Copy-Item "$root\LICENSE" "$stage\LICENSE.txt"
Copy-Item "$ffmpeg\LICENSE.txt" "$stage\licenses\FFmpeg.txt"
Copy-Item "$root\docs\ffmpeg-source.txt" "$stage\licenses\FFmpeg source.txt"
& "$PSScriptRoot\collect-licenses.ps1" "$stage\licenses\Rust packages.txt"

$portable = Join-Path $output "ShadowCut-$version-Portable.zip"
$setup = Join-Path $output "ShadowCut-$version-Setup.exe"
Compress-Archive "$stage\*" $portable -Force
& $compiler /Qp "/DAppVersion=$version" "/DSourceDir=$stage" "$root\installer.iss"
if ($LASTEXITCODE -ne 0) { throw 'The installer could not be built.' }

Get-FileHash $setup, $portable -Algorithm SHA256 |
    ForEach-Object { '{0}  {1}' -f $_.Hash.ToLower(), (Split-Path -Leaf $_.Path) } |
    Set-Content "$output\SHA256SUMS.txt" -Encoding ascii
Get-Content "$output\SHA256SUMS.txt"
