# WinPE Finish Checklist

Use this checklist on the Windows machine after cloning the repo there.

## Prerequisites

- Windows ADK installed with the WinPE add-on.
- `copype.cmd`, `oscdimg.exe`, `dism.exe`, and `MakeWinPEMedia.cmd` resolvable from the ADK path.
- `winpe/pbs-recovery.json` populated with the real repository and recovery settings.
- `pbs-recover.exe` copied into `winpe/payload/` alongside `restore-plan.json`.
- `winpe/payload/restore-plan.json` exported from `agent-cli export-plan` if you want a preseeded restore path.
- `winpe/drivers/` filled only if the target hardware needs extra NIC or storage drivers.
- `winpe/payload/` populated if you are shipping a launcher or helper binary.

## Build

- Run `winpe/build.ps1 -BuildIso`.
- Run `winpe/build.ps1 -BuildUsb -UsbDriveLetter <drive-letter>` once the ISO build is clean.
- Confirm `winpe/out/build-manifest.json` was written and matches the inputs you expected.
- Confirm `winpe/out/winpe-amd64/media/` contains the staged WinPE tree before writing USB media.

## Boot validation

- Boot the ISO in a VM and confirm the recovery launcher starts.
- Confirm the WinPE environment loads `pbs-recovery.json`.
- Confirm `pbs-recover.exe` can read the runtime payload paths in strict mode.
- Confirm network connectivity to PBS works before attempting a restore.
- Confirm the recovery flow can browse a snapshot and select a restore point.
- Confirm a restore to a blank test disk completes and boots.

## Failure modes to check

- Missing ADK tools fail early with a clear message.
- Missing `pbs-recovery.json` fails before the media is written.
- Missing driver trees do not block a generic build.
- Missing BitLocker unlock input is reported before a destructive restore.
- Missing payload files are reported if you expect a restore helper in WinPE.

## Acceptance

- The ISO boots in a VM without manual file copying.
- The USB boots on the target hardware class.
- The recovery config is read from the media and not from a hardcoded path.
- The restore flow can complete end to end on a disposable test target.
