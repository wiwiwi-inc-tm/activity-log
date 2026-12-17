# Testing Windows features from a Mac

Run portable tests on your Mac. To test live collectors, use a Windows VM with the Event Log service and a signed-in copy of Outlook.

- System uses `EvtQuery`, `EvtNext` and `EvtRender` through the `windows` crate in `core/src/platform/windows.rs` and `core/src/collect/system/windows.rs`.
- Outlook uses COM through `IDispatch` and `CoCreateInstance(Outlook.Application)` in `core/src/collect/outlook/windows.rs` and `core/src/platform/windows.rs`.

Both collectors use `#[cfg(target_os = "windows")]`. The parent module's `imp` alias selects `macos` on a Mac and `fallback` on unsupported systems.

Docker Desktop on macOS runs Linux containers. Windows containers require a Windows host. Wine lacks the Windows Event Log service and a registered Outlook COM server, even inside Docker.

## The three tiers

|                                  | Portable parse/query | Win32 Event Log (live) | Outlook COM (live)           | Win `cfg` compile-check |
| -------------------------------- | -------------------- | ---------------------- | ---------------------------- | ----------------------- |
| **Tier 0 · `cargo test` on Mac** | Yes                  | No                     | No                           | No                      |
| **Tier 1 · `cargo-xwin` on Mac** | No                   | No                     | No                           | Yes                     |
| **Tier 2 · Vagrant Windows VM**  | Yes                  | Yes                    | Yes _(if Outlook installed)_ | Yes                     |

### Tier 0 · Portable logic (runs on your Mac now)

The pure functions (query building, XML/JSON parsing, normalization) are
compiled under `#[cfg(any(target_os = "windows", test))]`, so they run in plain
`cargo test` on macOS:

```bash
pnpm core:test      # or: pnpm verify
```

Covered in `core/src/collect/system/tests.rs` and
`core/src/collect/outlook/tests.rs`.

### Tier 1 · cargo-xwin compile-check (no Docker)

[cargo-xwin](https://github.com/rust-cross/cargo-xwin) checks the whole workspace, including Tauri, against `x86_64-pc-windows-msvc`. The first run downloads the Microsoft CRT and SDK.

```bash
nix develop .#windows -c pnpm win:check              # clippy -D warnings, all crates + tests
nix develop .#windows -c pnpm desktop:build:windows  # NSIS installer
```

- The `windows` flake shell provides the Rust MSVC target, cargo-xwin, LLVM
  (`clang-cl`, `lld-link`, `llvm-rc`) and NSIS.
- The Mac compiles Windows tests without running them. Use
  Tier 2 or the `Windows` CI workflow to execute them.
- MSI (WiX) bundles can only be produced on a Windows host.

### Tier 2 · Windows VM for live tests

A committed VMware Fusion + Packer setup boots Windows 11 (ARM) and runs the
live collectors, driven from your Mac terminal. Full setup and commands:
[`infra/windows-vm/README.md`](../infra/windows-vm/README.md).

```bash
pnpm win:box:build   # one-time: build the Windows 11 ARM box (needs a Win 11 ARM ISO)
pnpm win:up          # boot + provision (Rust + MSVC build tools)
pnpm win:test        # rsync working tree → cargo test in the VM (live Event Log)
pnpm win:halt
```

**Outlook COM** needs Outlook installed + signed in inside the VM. That's a
manual step that requires a license. The
Event Log path works out of the box.

## Alternatives & future options

- **Intel Macs**: skip Packer. A public x86 Windows Vagrant box works directly
  with a VirtualBox/VMware provider. The committed config targets Apple Silicon
  (Windows-on-ARM), which has no public prebuilt box.
- **Synced folder**: we use one-way `rsync` because VMware HGFS shared folders
  are unreliable on a Windows-on-ARM guest. SMB or provider-native shared
  folders are alternatives if you need two-way sync.
- The [Windows workflow](../.github/workflows/windows.yml) runs Clippy on
  all targets and again with production dependencies, then the whole workspace
  test suite and Credential Manager tests. Release runs it on the prepared
  commit before signing. Run it on a branch with
  `gh workflow run windows.yml --ref <branch>`. A Windows minute costs two
  Linux ones, so neither pull requests nor pushes to main run it. Hosted runners
  have no Outlook, so COM stays uncovered there. Linux CI includes desktop
  tests on every pull request, push to main and manual run.
- **Self-hosted Windows runner with Outlook**: would enable automated COM tests.
