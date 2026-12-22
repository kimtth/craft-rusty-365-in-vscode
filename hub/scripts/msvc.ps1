# Loads the build environment of a Visual Studio that has the x64 C++ libraries. Rust picks the
# newest Visual Studio by itself, even when its C++ libraries are not installed.
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vcvars = & $vswhere -products * -property installationPath | ForEach-Object {
    $complete = Get-ChildItem "$_\VC\Tools\MSVC\*\lib\x64\msvcrt.lib" -ErrorAction SilentlyContinue
    $script = "$_\VC\Auxiliary\Build\vcvars64.bat"
    if ($complete -and (Test-Path $script)) { $script }
} | Select-Object -First 1
if (-not $vcvars) { throw 'Install the "Desktop development with C++" workload of Visual Studio.' }
& $env:ComSpec /c "`"$vcvars`" >nul && set" | ForEach-Object {
    $name, $value = $_ -split '=', 2
    if ($name -and $null -ne $value) { Set-Item "env:$name" $value }
}
