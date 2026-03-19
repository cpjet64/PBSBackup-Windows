# Windows PBS Agent Spec

## Overview

This project builds a Windows-native client/agent compatible with Proxmox Backup Server (PBS). It provides:
- VSS-based hot backups (application-consistent where writers exist)
- Full image backups suitable for bare-metal recovery
- Single-file restore (from file archive and/or image-based workflows)
- A privileged Windows service (Session 0) plus a user-session tray UI
- Offline system restore via WinPE recovery media
- Optional on-disk recovery partition for “reboot and restore”
- Block-delta restore optimization (skip writing blocks already matching target snapshot)

PBS compatibility is defined as:
- Matching the PBS backup and reader protocol upgrade workflows
- Using PBS blob/index formats (.blob/.fidx/.didx) exactly
- Preserving encryption semantics (AES-256-GCM, zstd, digest rules)
- Producing snapshots that PBS can manage normally

## Goals

- Backup a Windows physical machine to PBS with incremental, deduplicated uploads.
- Support both UEFI/GPT and BIOS/MBR systems.
- System restore is performed offline (WinPE), not in-place on the running OS volume.
- Provide a “consumer-simple” operational model: install agent, enroll to PBS, schedule backups, restore files, create recovery media, optionally enable on-disk recovery.

## Non-goals

- Implement PBS server features on Windows.
- Implement a Windows kernel driver unless later justified.
- Provide guaranteed application-consistent backups for apps without VSS writers.
- Replace Windows Update / WinRE behavior; we integrate with it carefully.

## Compatibility targets

- Windows 10/11 (x64) and Windows Server 2019+ (x64).
- Filesystems: NTFS primary; FAT32 for ESP; optional ReFS as future work.
- Storage: GPT/MBR, SATA/NVMe, basic disks; dynamic disks as future work.
- BitLocker: support restore flows that can unlock volumes (WinPE prompting or key escrow).

## Architecture

### Components

- `agent-service` (Windows service)
  - Runs scheduled backups and restores
  - Holds credentials and encryption keys
  - Implements VSS requester logic
  - Implements PBS protocol sessions (backup + reader)
  - Exposes local IPC endpoints to tray and CLI
  - Writes logs and telemetry

- `agent-tray` (user-session tray app)
  - Shows job status, last run, next run, repository connectivity
  - Provides “Run backup now”, “Browse restore points”, “Restore file…”
  - Provides “Create recovery media” and “Enable recovery partition” flows
  - Authenticates to the service via IPC and user identity

- `agent-cli` (optional)
  - Useful for headless servers, scripting, support diagnostics
  - Talks to service over IPC, not directly to PBS

- `pbs-recover` (WinPE launcher)
  - Text-mode recovery launcher for WinPE
  - Consumes `pbs-recovery.json` and optional restore plans

- `pbs-compat` (library)
  - Implements PBS wire protocol logic and formats used by the agent
  - Modules:
    - `wire`: HTTP/2 upgrade sessions, endpoints, error mapping
    - `formats`: .blob/.fidx/.didx encode/decode, manifest helpers
    - `crypto`: encryption key management, digest rules, streaming enc/dec
    - `repository`: datastore layout, snapshot naming, namespace handling

- `win-platform` (library)
  - Windows integrations behind stable interfaces:
    - `vss`: snapshot creation, enumeration, cleanup
    - `backup_api`: BackupRead/BackupWrite wrappers + privilege enabling
    - `disk`: enumerate disks/partitions; read raw volumes
    - `boot`: BCD/BCDBoot/ReAgentC helpers; WinRE state inspection
    - `winpe`: WinPE build orchestration hooks (external tools wrapper)

### Repo layout

- `/crates/pbs-compat`
- `/crates/win-platform`
- `/crates/agent-service`
- `/crates/agent-tray`
- `/crates/agent-cli`
- `/crates/pbs-recover`
- `/crates/common` (logging, config schema, shared RPC types)
- `/winpe/` (WinPE build inputs, templates, drivers, and recovery-media packaging assets)
- `/docs/` (user/admin docs, troubleshooting, developer notes)
- `/ci/` (CI pipelines, PBS test harness)
- `/tests/` (integration tests)

## Data model and PBS snapshot schema

Each backup run creates a single PBS snapshot containing:
- `machine.json.blob` (machine identity, OS version, agent version)
- `disks.json.blob` (disk/partition inventory: disk id, partition table, offsets, sizes, FS type)
- `boot/esp.winar.didx` (ESP content archive captured from live ESP)
- `boot/bcd-export.blob` (exported BCD or structured boot metadata)
- `volumes/<id>.img.fidx` for each protected partition/volume image (fixed-size chunks)
- `files/<volume>.winar.didx` optional file archive for fast single-file restore (dynamic chunks)
- `logs/<timestamp>.log.blob` run log

Naming convention is stable and versioned to enable future forward-compat parsing.

## Backup workflows

### VSS hot backup workflow (service)

1. Preflight:
   - Ensure service has SeBackupPrivilege enabled
   - Validate repository connectivity (PBS API)
   - Resolve target volumes and “critical system partitions”

2. Create VSS snapshots:
   - Create one snapshot set containing necessary volumes
   - Enforce timeouts and writer status handling

3. Capture ESP:
   - Read ESP contents from live volume (not VSS)
   - Encode to file archive stream

4. Stream data to PBS:
   - Open PBS backup protocol session (HTTP/2 upgrade)
   - Upload:
     - small blobs (metadata, logs)
     - fixed-index streams for images
     - dynamic-index streams for file archives
   - Call `finish` to commit snapshot

5. Cleanup:
   - Release VSS snapshots
   - Write run status for tray display

### Image backup format

- Fixed chunk size default: 4 MiB (configurable)
- Each protected partition is backed up as a raw image stream
- The `.fidx` corresponds to the image size and chunk size
- Incremental behavior:
  - Service may download previous snapshot chunk list and avoid uploading chunks already present on server

### File archive format (winar)

`winar` is a Windows archive focused on correct restore semantics for NTFS:
- Captures:
  - file data
  - security descriptors (ACLs)
  - timestamps
  - alternate data streams
  - reparse points and symlink/junction metadata
- Uses BackupRead semantics for ingestion and BackupWrite semantics for restore
- Stored as a dynamic-index stream in PBS; PBS treats it as opaque bytes

## Restore workflows

### Live single-file restore (running Windows)

- Default restore is “restore to…” path to avoid overwriting in-use files
- Optionally allow “in place” restore with:
  - safety checks
  - locked-file detection and warning
- Restore process:
  1. Open PBS reader session
  2. Download required archive(s)
  3. Extract file(s) and metadata
  4. Apply security descriptors and timestamps

### Live non-system volume restore (running Windows)

- Only supported when target volume can be taken offline/dismounted.
- If volume is in use, require offline restore.

### Offline system restore via WinPE

- Boot into WinPE recovery media or on-disk recovery partition.
- Process:
  1. Connect to PBS (network config + TLS trust + token)
  2. Select machine snapshot + restore point
  3. Partition stage:
     - Recreate GPT/MBR partition table
     - Create partitions (ESP, MSR if needed, OS, recovery)
  4. Write stage:
     - Restore partition images from `.fidx` streams
     - Restore ESP content
  5. Boot stage:
     - Rebuild boot files (BCDBoot/BCD edits)
     - Validate boot target
  6. Reboot into Windows

WinPE restore must support driver injection (NIC/storage) and offline disk identification safety.

## On-disk recovery partition

### Goals

- Provide an optional recovery partition that can boot a custom WinPE image capable of restoring from PBS.
- Provide “set next boot to recovery and run restore plan” automation.

### Requirements and constraints

- Use a separate recovery partition sized appropriately for WinRE/WinPE and future updates.
- Must not break existing WinRE unless user explicitly opts in.
- Must include rollback/uninstall path.

### Implementation approach

- Create a “PbsRecovery” partition (size configurable; recommendation 1–2 GB).
- Place a signed WinPE WIM and agent restore binary in the partition.
- Create a BCD boot entry pointing to the WIM (RAMDisk boot).
- Service can set “next boot” to the recovery entry and write a restore plan file that WinPE reads on startup.

## Block-delta restore

### Objective

Speed up restore by avoiding downloading/writing chunks already matching the desired snapshot.

### Algorithm

- For each chunk position:
  - Read target disk bytes
  - Compute digest using PBS rules (unencrypted: hash plaintext; encrypted: hash plaintext concatenated with key)
  - Compare to `.fidx` digest
  - Skip if equal; otherwise download/decode chunk and write

### Fallbacks

- If target disk is blank or hashing is slower than download, fall back to full restore.
- If errors occur reading target disk, fall back to full restore.
- If chunk verification fails repeatedly, fail the restore (default) or offer best-effort mode (advanced).

## IPC design: service ↔ tray

- Transport: named pipes (local only)
- Authentication:
  - Service authenticates the connecting user SID
  - Role-based authorization in service (view status vs administer backups vs restore)
- Message schema:
  - Request/response RPC with versioned structs
  - Event subscription for status updates

## Security model

- Secrets:
  - PBS API token stored DPAPI-protected, machine scope
  - Encryption key material stored DPAPI-protected; optional passphrase prompt in tray UI
- Privileges:
  - Service runs with only required privileges; enable SeBackup/SeRestore when needed
- TLS:
  - Use OS trust store
  - Optional certificate pinning (advanced)
- Runtime policy:
  - Optional local upload cache for queued backup data
  - Separate upload and download transfer limits, disabled by default
- Logging:
  - Redact secrets; include correlation IDs

## CI and verification

- Unit test formats library against published format specs
- Integration test against a PBS instance:
  - backup -> finish -> list snapshot -> restore validation
- Windows VSS test matrix:
  - multiple volumes, high IO churn, common writer states
- WinPE restore tests:
  - boot ISO, restore, verify boot
  - driver injection validation

## Open questions

- The exact scope of NTFS metadata support for file-archive restores (ADS, EFS, reparse points): decide and document.
- BitLocker restore UX and key sourcing (prompt vs policy).
- Whether to vendor any upstream AGPL crates or implement clean-room compatibility from the published specs.
