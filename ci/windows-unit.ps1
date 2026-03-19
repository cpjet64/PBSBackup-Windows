Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot\..
& $env:USERPROFILE\.cargo\bin\cargo.exe test --quiet
