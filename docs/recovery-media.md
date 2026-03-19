# Recovery Media

This document describes the intended WinPE recovery-media flow for the Windows PBS agent.

## Purpose

WinPE recovery media is the offline restore environment for bare-metal recovery and boot repair.
It is the supported path for restoring the OS disk, rebuilding partitions, and applying boot
configuration without trying to overwrite the running system.

## Intended Contents

- WinPE build inputs and packaging scripts (`winpe/build.ps1`)
- Driver packs for storage and network hardware (`winpe/drivers/`)
- A signed restore binary that can connect to PBS (`pbs-recover.exe`)
- Restore-plan handoff files written by `agent-cli export-plan`
- Boot wiring for USB/ISO media and optional on-disk recovery partitions
- Optional runtime tuning for a local upload cache and transfer limits. The default
  configuration leaves throttling disabled.

## Restore Flow

1. Boot into WinPE.
2. Connect to PBS using the repository credentials and pinned trust state.
3. Load the restore plan for the target machine.
4. Recreate the partition layout if needed.
5. Restore the OS, ESP, and other selected volumes.
6. Repair boot entries and reboot into Windows.

## Current Status

- The repo contains the WinPE build inputs, example recovery config, and documentation.
- The actual ADK/DISM/BCDBoot execution must be run on a Windows host.
- The Windows-only restore and disk I/O logic still needs to land later.

## Related Docs

- [`../spec.md`](../spec.md)
- [`../winpe/README.md`](../winpe/README.md)
- [`./windows-machine-handoff.md`](./windows-machine-handoff.md)
