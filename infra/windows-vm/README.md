# Windows test VM (VMware Fusion + Packer)

Use this Windows 11 ARM VM on a Mac to test Win32 Event Log and Outlook COM. Both require Windows services unavailable in Docker and Wine.

## One-time setup

1. Install **VMware Fusion** (free for personal use).
2. Install **Vagrant**, the `vagrant-vmware-desktop` plugin, and the VMware
   Vagrant Utility.
3. Supply a **Windows 11 ARM64 ISO** at `packer/iso/Win11_ARM64.iso` (set
   `iso_path`/`iso_checksum` in `packer/windows11-arm.pkr.hcl` or via `-var`).
4. Build the base box: `pnpm win:box:build`, then
   `vagrant box add activity-log/windows-11-arm packer/activity-log-windows-11-arm.box --force`.

## Daily use (from the repo root)

| Command                              | Action                                                           |
| ------------------------------------ | ---------------------------------------------------------------- |
| `pnpm win:up`                        | Boot + provision the VM (installs Rust + MSVC build tools)       |
| `pnpm win:test`                      | rsync the working tree → `cargo test` (live Event Log) in the VM |
| `pnpm win:collect`                   | Run the CLI collector in the VM                                  |
| `pnpm win:halt` / `pnpm win:destroy` | Stop / delete the VM                                             |

`win:test` and `win:collect` run `vagrant rsync` to copy changes to `C:\vagrant`. Edits in the VM stay there.

For Outlook COM, install a licensed copy of Outlook in the VM and sign in manually.

See [`docs/testing-windows-on-mac.md`](../../docs/testing-windows-on-mac.md) for
the full strategy, including the cargo-xwin compile-check tier and the
Docker/Wine limitations.
