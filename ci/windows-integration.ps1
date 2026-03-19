Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($env:PBS_RUN_WINDOWS_INTEGRATION -ne '1') {
    throw 'PBS_RUN_WINDOWS_INTEGRATION=1 is required'
}
Set-Location $PSScriptRoot\..
& $env:USERPROFILE\.cargo\bin\cargo.exe test --test windows_backup_smoke -- --ignored
& $env:USERPROFILE\.cargo\bin\cargo.exe test --test windows_file_archive_smoke -- --ignored
