<#
.SYNOPSIS
    Builds FerTerm's installer: an .msi for the user who runs it.

.DESCRIPTION
    Goes from a checkout to the package in one step:

      1. reads the version from the workspace (Cargo.toml),
      2. builds the release binary, unless it is given one,
      3. restores the WiX Toolset, the .NET tool pinned in
         .config\dotnet-tools.json,
      4. builds the package from ferterm.wxs,
      5. has Windows Installer's own validation check it,
      6. says where the package is.

    It needs cargo and the .NET SDK. Nothing is installed by it: the WiX
    Toolset goes into the NuGet cache of the user, where cargo's crates
    have their like.

    Run it from anywhere, in Windows PowerShell 5.1 or later:

        powershell -NoProfile -ExecutionPolicy Bypass -File packaging\build-installer.ps1

    The policy is named because Windows does not run scripts at all until
    it is told to. It holds for this one run and changes no setting.

.PARAMETER Exe
    A ferterm.exe to package, in place of building one.

.PARAMETER OutDir
    The folder the package is written to. Without it: the folder
    "installer" in cargo's target folder.

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File packaging\build-installer.ps1

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File packaging\build-installer.ps1 -Exe C:\builds\ferterm.exe -OutDir C:\builds
#>
[CmdletBinding()]
param(
    [string]$Exe,
    [string]$OutDir
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$packaging = $PSScriptRoot
$repo = Split-Path -Parent $packaging
$manifest = Join-Path $repo 'Cargo.toml'
# The program's icon, which the entry among the installed apps shows. It is
# the file the icon in the executable is made from.
$icon = Join-Path $repo 'crates\ferterm\resources\ferterm.ico'
if (-not (Test-Path -LiteralPath $icon -PathType Leaf)) { throw "There is no icon at '$icon'." }

# The .NET tools report how they are used unless they are told not to.
$env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'
$env:DOTNET_NOLOGO = '1'

# Runs a program and returns what it wrote, or $null if it failed. Only its
# exit code says whether it failed: cargo and dotnet write their progress to
# the error stream, which PowerShell would otherwise take for a failure.
function Invoke-Program([string]$Program, [string[]]$Arguments) {
    $ErrorActionPreference = 'Continue'
    $written = & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { return $null }
    if ($null -eq $written) { return '' }
    return $written
}

# Runs a program, showing what it writes, and stops the script if it fails.
function Invoke-Step([string]$What, [string]$Program, [string[]]$Arguments) {
    $ErrorActionPreference = 'Continue'
    & $Program @Arguments | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "$What failed (exit code $LASTEXITCODE)." }
}

foreach ($program in 'cargo', 'dotnet') {
    if (-not (Get-Command $program -ErrorAction SilentlyContinue)) {
        throw "$program is not on the PATH. The installer is built with cargo and the .NET SDK."
    }
}

# The version is in one place, the workspace's Cargo.toml, and cargo is asked
# for it so that nothing here has to know how that file is laid out.
$metadata = Invoke-Program 'cargo' @('metadata', '--no-deps', '--format-version', '1', '--manifest-path', $manifest)
if ($null -eq $metadata) { throw 'cargo metadata failed.' }
$metadata = ($metadata | Out-String) | ConvertFrom-Json
$package = @($metadata.packages | Where-Object { $_.name -eq 'ferterm' })
if ($package.Count -ne 1) { throw 'The workspace has no package called ferterm.' }
$version = [string]$package[0].version

# Windows Installer knows three numbers and nothing after them. It tells two
# packages of one product apart by them, so a version it cannot hold is
# refused here and not shortened.
if ($version -notmatch '^(\d+)\.(\d+)\.(\d+)$' -or [int]$Matches[1] -gt 255 -or [int]$Matches[2] -gt 255 -or [int]$Matches[3] -gt 65535) {
    throw "The version '$version' is not one Windows Installer can hold: three numbers, at most 255.255.65535."
}

if ($Exe) {
    if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) { throw "There is no file at '$Exe'." }
    $Exe = (Resolve-Path -LiteralPath $Exe).Path
}
else {
    Write-Host "Building the release binary of FerTerm $version..."
    $build = @('build', '--release', '--locked', '--package', 'ferterm', '--manifest-path', $manifest)
    try { Invoke-Step 'cargo build' 'cargo' $build }
    catch {
        # On some machines a build fails now and then on a file that was
        # just written and cannot be found or opened. Fewer jobs at a time
        # get through, and what the first try compiled is kept.
        Write-Host 'The build failed. Trying once more, two jobs at a time...'
        Invoke-Step 'cargo build' 'cargo' ($build + @('--jobs', '2'))
    }
    $Exe = Join-Path ([string]$metadata.target_directory) 'release\ferterm.exe'
    if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) { throw "cargo built no '$Exe'." }
}

if (-not $OutDir) { $OutDir = Join-Path ([string]$metadata.target_directory) 'installer' }
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
[void](New-Item -ItemType Directory -Force -Path $OutDir)
$msi = Join-Path $OutDir "FerTerm-$version-x64.msi"

# WiX is given a folder to work in, which is removed at the end. Left to pick
# one itself, it leaves the compressed program behind in the temporary folder
# with every build.
$work = Join-Path ([System.IO.Path]::GetTempPath()) ('ferterm-installer-' + [guid]::NewGuid().ToString('N'))

# dotnet finds the tool by the manifest in the folder it is run in, or above.
Push-Location $repo
try {
    Write-Host 'Restoring the WiX Toolset...'
    Invoke-Step 'dotnet tool restore' 'dotnet' @('tool', 'restore')

    Write-Host "Building $msi..."
    Invoke-Step 'wix build' 'dotnet' @(
        'tool', 'run', 'wix', '--', 'build',
        '-arch', 'x64',
        '-d', "Version=$version",
        '-d', "FerTermExe=$Exe",
        '-d', "FerTermIcon=$icon",
        '-intermediatefolder', $work,
        '-pdbtype', 'none',
        '-out', $msi,
        (Join-Path $packaging 'ferterm.wxs'))

    # The rules a package has to keep for Windows Installer to install,
    # repair and remove it properly (the ICEs). An error stops the script.
    # The warnings that are expected are told in packaging\README.md.
    Write-Host 'Validating the package...'
    Invoke-Step 'wix msi validate' 'dotnet' @('tool', 'run', 'wix', '--', 'msi', 'validate', '-intermediateFolder', $work, $msi)
}
finally {
    Pop-Location
    if (Test-Path -LiteralPath $work) { Remove-Item -LiteralPath $work -Recurse -Force }
}

$size = '{0:N0}' -f (Get-Item -LiteralPath $msi).Length
Write-Host ''
Write-Host "Packaged $Exe"
Write-Host "Installer ($size bytes): $msi"
