# Releases

Only the [Release workflow](.github/workflows/release.yml) creates release tags. For the steps a user
takes to update, see [Updating the app](desktop/README.md#updating-the-app).

## Choose the version

From a checkout with tags, use `nix develop -c pnpm release:preview` to see the proposed version and unreleased changes. `nix develop -c pnpm release:changelog` regenerates `CHANGELOG.md` locally. Both use git-cliff and run offline by default. Set both `GITHUB_REPO` (`owner/repo`) and `GITHUB_TOKEN` to include GitHub data. Once `CHANGELOG.md` contains GitHub data, `release:changelog` requires both variables to preserve it.

Run **Actions → Release → Run workflow** on `main` after Linux CI passes for its current head on a push or manual Linux run. The release uses the Cargo workspace version if it is newer than the latest tag. Otherwise, git-cliff bumps the previous tag from Conventional Commits. This makes the first packaged release `v1.0.0`, matching the Windows test installer. An override takes plain `X.Y.Z`. It must be newer than every release tag and at least as high as the Cargo version. It can equal the Cargo version while that version has no tag.

## Build and publish

Release prepares the version and changelog commit, then builds Windows x64 NSIS, macOS arm64 DMG and `.app.tar.gz`, and Linux x64 AppImage, DEB and RPM from that commit. The builds and both native checks verify the prepared SHA before running. All three must pass before signing, including on dry runs. The builds add `desktop/tauri.release.conf.json`, which turns on Tauri's update files. The Windows build also installs the newest published release's setup, writes marker files and a test credential, runs the new setup as an update (`/P /UPDATE`), and checks that the markers, the credential and the install folder are kept (`scripts/release_windows_data.ps1`; skipped while no published release has a setup). On `main` the `assemble` job then signs the update files and writes `latest.json` ([Update signing](#update-signing)). For a live release, once those checks pass, Release pushes the commit and tag together, attaches the installers, `latest.json` and the git-cliff notes to a draft, and publishes it. Apps find the update only once the release is published.

Artifact downloads verify the uploaded digest and fail the workflow if it differs.

CI uses the repository's `GITHUB_TOKEN` to add GitHub usernames, pull request links, first-time contributors, and links comparing consecutive tags. The draft notes use the same template as `CHANGELOG.md` for the new version.

- Turn on `draft` to edit the notes before publishing from Releases.
- Turn on `dry_run` to build and validate the bundles, update files and notes as workflow artifacts without pushing or creating a release. `dry_run` is the only way to run Release on a branch other than `main`; see [Update signing](#update-signing).
- If an upload fails after the tag was pushed, re-run the failed job in the same workflow run to finish the draft. If `main` advanced before the push, start a new run once the new head passes Linux CI.
- Use **Actions → Desktop Build (All OS)** to build installers for a branch without cutting a release, and **Actions → Windows** or **Actions → macOS** to check a branch. Run by hand, Desktop Build builds the same installers, the macOS `.app` included, but no update files, and skips the Windows data check and the update checker.

The publish job uses GitHub's workflow token by default. Rules that require a pull request, checks, or special permissions for a tag can block the push. In that case, set the `RELEASE_PAT` repository secret to a contents-write token whose identity can bypass those rules, or configure a GitHub App with the corresponding bypass.

The default token's push skips CI for the release commit and its tag. A push with `RELEASE_PAT` triggers CI. Either way, the Windows and macOS checks already passed on that commit inside Release.

## Update signing

The app installs an update only if the one key it trusts signed it. Its public key is `plugins.updater.pubkey` in `desktop/tauri.conf.json`; the private key signs each release's update files (the Windows setup, the macOS `.app.tar.gz`, the AppImage, the DEB and the RPM). The signature covers the version too, so a signed file can't be offered as another version.

- **The `release` environment:** a GitHub environment named `release` whose deployment branches are limited to `main`. It holds the secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Only the `assemble` job uses it, and that job runs only on `main`, so the key signs nothing else.
- **`latest.json`:** Release's update manifest, attached to every release. It holds the `version`, the `notes` the app shows before the download (this release's git-cliff section; left out when blank), and one entry per update file under the updater's default keys: `windows-x86_64-nsis`, `darwin-aarch64-app`, `linux-x86_64-appimage`, `linux-x86_64-deb` and `linux-x86_64-rpm`. An app reads only its own bundle's entry, from the latest release. The manifest itself is not signed.
- **The check:** `assemble` signs every update file, writes `latest.json` and runs [`check-update-files`](cli/src/bin/check-update-files/main.rs) with the manifest, staging directory and public key from `desktop/tauri.conf.json`. The checker requires exactly the five platforms above and URLs under this tag’s release asset prefix. The release fails unless every entry names its own target's installer and its signature verifies over the staged file and names the release's version.
- **Branch dry runs:** Release with `dry_run` on a branch skips the `main` checks, builds everything, and runs `assemble-disposable` instead of `assemble`. That job has no environment: it generates a throwaway key without a password, signs and checks with that key alone, and ends with the `release-assets` artifact (installers, update files, `latest.json` and the checker's output). The `publish` job doesn't run, so nothing is pushed or published. A dry run on `main` signs with the production key and stops before pushing.

The manifest and its release notes are unsigned. Read the [trust limits](SECURITY.md#intended-behaviour),
including the staging window for privileged DEB and RPM installs.

### Create or replace the key

From the checkout root, replace the example path with an absolute path in a private folder
outside the checkout. The command runs inside `desktop/`, so a relative output path would
put the key there. Choose a password at the prompt.

```bash
pnpm --dir desktop exec tauri signer generate -w /absolute/private/folder/updater.key
```

1. Put the contents of `updater.key.pub` into `plugins.updater.pubkey`.
2. Put the contents of `updater.key` and the password into the `release` environment's secrets.
3. Keep `updater.key` and its password in a password manager. Then delete `updater.key` and `updater.key.pub`; the public key stays in `desktop/tauri.conf.json`.

There is one key, and an installed app trusts only the key it was built with. If the private key or its password is lost, or the key is changed, installed apps can't take any later update: everyone installs the next release by hand once, and it updates itself from then on. If the key leaks, make a new key, release with it, and tell people to install that release by hand. A leaked key alone delivers nothing: apps read `latest.json` only from this repository's GitHub Releases. Report a leak as [SECURITY.md](SECURITY.md) describes.
