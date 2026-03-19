# PBSBackup-Windows

Windows-native PBS agent and WinPE recovery media in one repo.

This workspace targets a Windows service + tray UX, VSS-based backups, and offline
restore via WinPE. The PBS wire/protocol layer and snapshot formats are implemented
clean-room. Windows-specific capture and restore logic still need Windows to finish.

## Ubuntu workflow

```bash
cargo test --workspace
cargo run -p agent-cli -- --help
cargo run -p agent-cli -- export-plan --snapshot-id <uuid> --target ./restore-target --output winpe/payload/restore-plan.json
cargo run -p agent-cli -- validate-winpe --config winpe/pbs-recovery.json.example
```

These commands validate the repo layout, check the WinPE config schema, and produce a
restore-plan bundle for the recovery media payload.

## Windows workflow (WinPE build)

On a Windows host with ADK + WinPE add-on installed:

1. Copy `winpe/pbs-recovery.json.example` to `winpe/pbs-recovery.json` and edit values.
2. Build `pbs-recover.exe` and copy it to `winpe/payload/`.
3. Drop any NIC/storage drivers into `winpe/drivers/`.
4. Run `winpe/build.ps1 -BuildIso` and optionally `-BuildUsb`.

If you need a local upload cache or link shaping for large restores, set the
`runtime.local_cache` and `runtime.transfer_limits` fields in `pbs-recovery.json`.
Leave the transfer limits unset to keep throughput unrestricted.

See [`docs/windows-machine-handoff.md`](./docs/windows-machine-handoff.md) and
[`winpe/finish-checklist.md`](./winpe/finish-checklist.md) for the full checklist.

## Repo layout

- `crates/agent-core`: backup orchestration engine
- `crates/agent-service`: Windows service host
- `crates/agent-cli`: operator CLI
- `crates/agent-tray`: tray/UI scaffold
- `crates/pbs-compat`: PBS wire protocol and formats
- `crates/pbs-recover`: WinPE text-mode launcher scaffold
- `crates/win-platform`: Windows integration boundary
- `winpe/`: WinPE build inputs and recovery-media assets
- `docs/`: operator and developer documentation
- `spec.md`: architecture and constraints
