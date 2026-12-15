$ErrorActionPreference = 'Stop'

$source = Join-Path -Path $PSScriptRoot -ChildPath 'framers.exe'
if (-not (Test-Path -LiteralPath $source -PathType Leaf)) {
    throw "Cannot find framers.exe next to the installer: $source"
}

$installDirectory = Join-Path -Path $HOME -ChildPath '.local\shares\framers'
$destination = Join-Path -Path $installDirectory -ChildPath 'framers.exe'
New-Item -ItemType Directory -Path $installDirectory -Force | Out-Null
Copy-Item -LiteralPath $source -Destination $destination -Force

Write-Output "Installed Framers at $destination"
