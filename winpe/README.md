# WinPE Recovery Media

This directory contains the Windows-side handoff for building the recovery USB.

## Required inputs

- A Windows host with the Windows ADK and WinPE add-on installed.
- This repository cloned on that Windows host.
- `winpe/pbs-recovery.json` populated with the real PBS repository and recovery settings.
- `pbs-recover.exe` built from `crates/pbs-recover` and copied into `winpe/payload/`.
- Optional driver trees under `winpe/drivers/`.
- Optional runtime payload under `winpe/payload/` for the restore launcher and helper binaries.

## Build outputs

- `winpe/out/build-manifest.json`: record of the inputs and resolved paths used for the build.
- `winpe/out/winpe-amd64/`: WinPE working root created by `copype`.
- `winpe/out/winpe-amd64/media/`: staged WinPE tree that can be written to a USB stick with `-BuildUsb`.
- `winpe/out/pbsbackup-winpe.iso`: bootable WinPE ISO, if `-BuildIso` is enabled.

## Build flow

1. Run `winpe/build.ps1` from a Windows shell.
2. Before the build, generate `winpe/payload/restore-plan.json` with `agent-cli export-plan` if you want a preseeded restore bundle in the media.
3. Run `agent-cli validate-winpe --config winpe/pbs-recovery.json.example` on Ubuntu first to catch schema drift before you touch the Windows host.
4. The script validates the ADK tools, creates the WinPE staging tree, and copies payloads, drivers, and `pbs-recovery.json`.
5. If `-BuildIso` is set, the script emits a bootable ISO in `winpe/out/`.
6. If `-BuildUsb` is set, the script calls the ADK USB media writer against the target drive letter.

Example:

```powershell
.\winpe\build.ps1 -BuildIso -BuildUsb -UsbDriveLetter E:
```

## Recovery config

`pbs-recovery.json` is the operator-editable file consumed by the WinPE launcher.

- `repository`: PBS endpoint, datastore, namespace, token, and certificate fingerprint.
- `restore`: unattended mode, BitLocker unlock policy, target defaults, and boot repair policy.
- `drivers`: storage and network driver search paths.
- `payload`: launcher, restore tool, and plan file locations inside WinPE.
- `runtime`: optional local cache directory/size and upload/download rate limits. Leave the
  transfer limits unset for unrestricted throughput.

The `plan_file` payload entry is intended for the JSON bundle emitted by `agent-cli export-plan`.

## Final handoff

Before calling the media done, work through [finish-checklist.md](finish-checklist.md) on the Windows host.
