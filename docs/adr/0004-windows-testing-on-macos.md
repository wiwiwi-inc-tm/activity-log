# Testing Windows features on macOS dev machines

Win32 Event Log and Outlook COM need Windows. Docker on macOS runs Linux containers. Wine lacks both services. We chose [three test tiers](../testing-windows-on-mac.md).

1. Run portable parsing and query tests with `cargo test` on any host using `#[cfg(any(target_os = "windows", test))]`.
2. Run Clippy on the whole workspace, including `activity-log-desktop`, and build the NSIS installer with cargo-xwin in the `windows` flake shell. We chose `x86_64-pc-windows-msvc` because `cross` in Docker targeting `x86_64-pc-windows-gnu` couldn't build the desktop crate. Its Wine runner couldn't load the Win32 import libraries.
3. Run live collectors in a Windows 11 ARM VM over SSH. The repository includes VMware Fusion, Packer and Vagrant configuration with one-way rsync. We chose Fusion for free personal use and Packer because no public Windows ARM Vagrant box was available. Install a licensed copy of Outlook manually for COM tests.

The original `windows-latest` job ran Clippy and `cargo test` on pushes to main and manually before merging Windows changes. Local `pnpm verify` on macOS misses Windows-only failures. We skipped automatic PR runs because a Windows minute cost 2 Linux minutes.

Note (2026-12-01): the `windows-latest` job no longer runs on each push to main. Release calls it on the prepared release commit and pushes the tag only after it passes, and it still runs by hand on a branch before a Windows-gated change merges. The decision above is unchanged.
