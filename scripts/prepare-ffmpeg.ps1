# Writes FFmpeg's import libraries again in Microsoft's format. The ones in the
# download work, but they cannot load FFmpeg on demand, which keeps the window
# small until the editor is opened. Needed once after unpacking FFmpeg.
$ErrorActionPreference = 'Stop'

$libraries = Join-Path (Split-Path $PSScriptRoot) 'third_party\ffmpeg\lib'
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$tool = & $vswhere -latest -products * -find 'VC\Tools\MSVC\*\bin\Hostx64\x64\lib.exe' |
    Select-Object -Last 1
if (-not $tool) { throw 'The Visual Studio Build Tools are not installed.' }

foreach ($definition in Get-ChildItem "$libraries\*.def") {
    $name = $definition.BaseName -replace '-\d+$'
    & $tool /nologo /machine:x64 "/def:$definition" "/name:$($definition.BaseName).dll" "/out:$libraries\$name.lib"
    if ($LASTEXITCODE -ne 0) { throw "$name.lib could not be written." }
    # Only programs that export functions themselves need this file.
    Remove-Item "$libraries\$name.exp"
}
