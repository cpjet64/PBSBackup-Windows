# Windows Machine Handoff Checklist

Use this after cloning the repo onto the Windows build host.

## Prerequisites

- Windows 10/11 x64 host with administrator access.
- Windows ADK and WinPE add-on installed.
- Network access to the PBS server or test endpoint.
- A USB stick with enough space for the WinPE output.
- Optional storage/NIC driver package for the target hardware.
- `winpe/pbs-recovery.json` populated with real repository details.

## Build Steps

- Clone the repo to the Windows host.
- Copy `winpe/pbs-recovery.json.example` to `winpe/pbs-recovery.json` and edit the values.
- On Ubuntu or Windows, run `agent-cli export-plan --snapshot-id <uuid> --target <restore-target> --output winpe/payload/restore-plan.json` for the snapshot you want to seed into WinPE.
- Run `agent-cli validate-winpe --config winpe/pbs-recovery.json.example` before moving the handoff to the Windows machine.
- Drop any required `.inf` drivers into `winpe/drivers/`.
- Run `winpe/build.ps1` with the intended output location.
- Confirm the script emits both the WinPE staging tree and the ISO image.
- If you are preparing a USB stick, stage the ISO or media tree onto the device after the build completes.

## Boot Validation

- Boot the ISO in a Windows VM first and confirm the launcher starts.
- Verify the recovery config is read from the USB or staged media.
- Verify network initialization and PBS connectivity.
- Verify BitLocker unlock behavior on a locked test volume.
- Run a dry-run restore before any destructive write.
- Perform one full restore to a blank test disk and confirm the machine boots after reboot.

## Failure Modes

- ADK missing or wrong version: install the required Windows ADK packages and rerun the build.
- NIC or storage driver missing: add the `.inf` package to `winpe/drivers/` and rebuild.
- TLS or auth failure: correct the PBS URL, token, and trust settings in `pbs-recovery.json`.
- BitLocker unlock failure: confirm the recovery key path or manual unlock flow.
- USB does not boot: rebuild the media, verify UEFI/legacy boot mode, and retest in a VM before trying hardware again.
