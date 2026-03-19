# WinPE Payload Scaffold

Place the Windows-built `pbs-recover.exe` launcher and the generated `restore-plan.json` bundle in this directory before running `winpe/build.ps1`.

Expected files:

- `pbs-recover.exe`: the WinPE text-mode launcher scaffold.
- `restore-plan.json`: the exported restore bundle from `agent-cli export-plan`.
- `launch.cmd`: optional wrapper if you want a custom startup sequence.

Anything else in this directory is copied into the WinPE media tree by `winpe/build.ps1`.
