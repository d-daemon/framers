$ErrorActionPreference = 'Stop'

$temporaryFile = New-TemporaryFile
$testRoot = $temporaryFile.FullName
Remove-Item -LiteralPath $testRoot
$originalHome = $HOME
$bundle = Join-Path -Path $testRoot -ChildPath 'release bundle'
$testHome = Join-Path -Path $testRoot -ChildPath 'user home'
$installer = Join-Path -Path $bundle -ChildPath 'install.ps1'
$source = Join-Path -Path $bundle -ChildPath 'framers.exe'
$localDirectory = Join-Path -Path $testHome -ChildPath '.local'
$sharesDirectory = Join-Path -Path $localDirectory -ChildPath 'shares'
$installDirectory = Join-Path -Path $sharesDirectory -ChildPath 'framers'
$destination = Join-Path -Path $installDirectory -ChildPath 'framers.exe'

try {
    New-Item -ItemType Directory -Path $testRoot | Out-Null
    New-Item -ItemType Directory -Path $bundle, $testHome | Out-Null
    Copy-Item -LiteralPath (Join-Path -Path $PSScriptRoot -ChildPath 'install.ps1') -Destination $installer
    Set-Variable -Name HOME -Value $testHome -Force

    Set-Content -LiteralPath $source -Value 'first release'
    & $installer
    if ((Get-Content -LiteralPath $destination -Raw).Trim() -ne 'first release') {
        throw 'Installer did not copy the executable to the required location.'
    }

    Set-Content -LiteralPath $source -Value 'updated release'
    & $installer
    if ((Get-Content -LiteralPath $destination -Raw).Trim() -ne 'updated release') {
        throw 'Installer did not replace the existing executable.'
    }

    Remove-Item -LiteralPath $source
    $missingSourceRejected = $false
    try {
        & $installer
    } catch {
        if ($_.Exception.Message -notlike 'Cannot find framers.exe next to the installer:*') {
            throw
        }
        $missingSourceRejected = $true
    }
    if (-not $missingSourceRejected) {
        throw 'Installer accepted a missing executable.'
    }
    if ((Get-Content -LiteralPath $destination -Raw).Trim() -ne 'updated release') {
        throw 'A failed install changed the existing executable.'
    }
} finally {
    Set-Variable -Name HOME -Value $originalHome -Force
    foreach ($path in @(
        $destination, $source, $installer, $installDirectory, $sharesDirectory,
        $localDirectory, $testHome, $bundle, $testRoot
    )) {
        if (Test-Path -LiteralPath $path) {
            Remove-Item -LiteralPath $path -Force
        }
    }
}
