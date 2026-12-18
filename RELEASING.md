# Releases

Only the [Release workflow](.github/workflows/release.yml) creates release tags. For installation instructions, see [Updating the app](desktop/README.md#updating-the-app).

## Choose the version

From a checkout with tags, use `nix develop -c pnpm release:preview` to see the proposed version and unreleased changes. `nix develop -c pnpm release:changelog` regenerates `CHANGELOG.md` locally. Both use git-cliff and run offline by default. Set both `GITHUB_REPO` (`owner/repo`) and `GITHUB_TOKEN` to include GitHub data. Once `CHANGELOG.md` contains GitHub data, `release:changelog` requires both variables to preserve it.

## Prepare a signed release PR

1. Sign in to GitHub CLI and configure a Git signing key that GitHub verifies. Run `nix develop -c pnpm release:pr`. The command clones the repository in a temporary directory, prepares the version and changelog, signs one commit with `git commit -S`, pushes a new `release/vX.Y.Z` branch, checks its signature on GitHub and opens a PR against `main`. Your checkout stays untouched. If PR creation fails after the push, verify the existing branch and open its PR on GitHub.
2. Review the changelog and workspace versions. Only `CHANGELOG.md`, the workspace version in `Cargo.toml` and local versions in `Cargo.lock` may change. After approval and green checks, squash merge the PR. Keep the release commit at the tip of `main` until the tag exists.
3. Wait for Linux CI to pass on that exact commit. Run **Actions → Release → Run workflow** on `main`. The workflow checks GitHub's verified signature and merged PR, validates the changes against the commit's sole parent and uses the first reviewed changelog section for release notes.

The PR command uses the Cargo workspace version if it is newer than the latest tag. Otherwise git-cliff calculates a bump from Conventional Commits. To choose a version, run `nix develop -c pnpm release:pr --version 1.2.3`. It must be newer than every release tag and at least as high as the Cargo version. The workflow version field is for branch dry runs.

## Build and publish

The three desktop builds and both native checks verify the prepared SHA before running. All must pass before signing, including on dry runs. The builds use `desktop/tauri.release.conf.json` to produce the update files. Windows also installs the latest published setup when available, writes markers and a test credential, runs the new setup with `/P /UPDATE` and checks that the markers, credential and install folder survived (`scripts/release_windows_data.ps1`).

Release stages the Windows x64 NSIS setup, macOS arm64 DMG and `.app.tar.gz`, and Linux x64 AppImage, DEB and RPM. It [signs five updates](#update-signing) and freezes the six unchanged files plus `latest.json` as `release-assets-<run ID>-<attempt>`. A separate runner checks this candidate. Downloads use the producer's artifact ID and verify the raw archive digest. The staging and assembly job summaries list the producer attempt, prepared SHA, artifact ID, archive digest and file hashes. A partial rerun may reuse successful jobs from earlier attempts of the same run only when their original records still match. A missing record or expired artifact stops the run.

- Use `dry_run` to stop after verification and ref checks. **A dry run on main requires a merged release PR and uses the production key.** A dry run on another branch uses a disposable key. Only dry runs are allowed off main.
- Use `draft` to edit the git-cliff notes before publishing from Releases. Release uses GitHub metadata for contributor names, pull requests, new contributors and tag comparisons. Edit only the notes. Before publishing manually, recheck the tag, target and all seven asset hashes against the verified candidate.
- Use **Actions → Desktop Build (All OS)** for branch installers including the macOS app, without update files, the Windows data check or the update checker. Run **Windows** or **macOS** by hand for the native checks.

Only `publish` requests write access. It rechecks the prepared commit and all seven hashes, checks that main still points at the reviewed commit and pushes only the annotated tag with a lease requiring it to be absent, then creates or resumes a draft. The tag records the candidate ID and a hash of the verification inputs. Release checks remote sizes and digests before and after publication and downloads assets to hash them if a digest is missing. It never replaces existing assets. Apps see the update only after publication.

If a push, upload or publication reply is lost, rerun **only the failed publish job** in the same run with the original verified candidate. It uploads missing files and checks existing ones. If main advanced before tagging, prepare a fresh release PR from its new head. If the branch already exists, preserve it until you have confirmed the earlier PR merged and no tag was created. Remove the old release branch before preparing that version again.

An interrupted upload can leave a draft asset in a state other than `uploaded`, such as `starter`. Publication stops and retries will keep failing while it remains. The workflow never deletes assets.

1. Pause other writers. Confirm the release is still a draft and match its target, annotated tag, candidate ID and record hash to the original verified run. Compare completed assets with the candidate's sizes and SHA-256 hashes.
2. Check the failed upload against the asset ID, name, state, size and timestamps. An authorized operator who confirms that the failed upload left an empty placeholder can remove just that placeholder by ID after rechecking the draft status. Never delete published or unverified assets.
3. Rerun only the failed publish job with the same verified candidate. If anything is uncertain or mismatched, keep publication suspended, preserve the last verified release and investigate. If the tag exists and the candidate is lost or recovery is unsafe, use a higher version after review. Never move or reuse the tag.

Before enabling releases, review who can write drafts, tags, main and workflows. Keep other writers out during publication. A draft can change between the last check and publication. Immutable releases protect assets only after publication. Publication uses the built-in workflow token. It needs no personal access token or bypass of main's review and signature rules.

## Update signing

The app trusts the one public key in `desktop/tauri.conf.json` at `plugins.updater.pubkey`. Its SHA-256 is pinned in `scripts/release_assets.py`. Each signature covers a file and binds the release version. The manual macOS arm64 DMG is excluded. Staging checks filenames and format markers, queries DEB and RPM metadata, and checks the macOS app's version, identifier and arm64 executable. These checks cannot prove the contents of an installer are safe.

- Restrict the `release` environment to the exact `main` branch and require independent approval. Keep `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` there alone. Confirm these controls separately before any run. GitHub can create a missing environment without protections. Review the workflow revision, dispatch SHA, native results and staged hashes before approval, including on reruns. Decline old workflow revisions.
- Only `sign-main` uses that environment. Its final step receives both secrets. Neither signer checks out the project or runs build code. Both use the image's Python and Node 24 and extract four pinned files from the Tauri 2.13.0 CLI and Linux x64 GNU npm packages. For an upgrade, independently verify both npm publication and Sigstore provenance against the reviewed Tauri source and publishing workflow, then review both archive SHA-512 pins and all four member SHA-256 pins together.
- The unsigned `latest.json` holds the version, this release's changelog section when present, and one URL and signature per target. The five targets are `windows-x86_64-nsis`, `darwin-aarch64-app`, `linux-x86_64-appimage`, `linux-x86_64-deb` and `linux-x86_64-rpm`. A separate job without keys or write access runs [`check-update-files`](cli/src/bin/check-update-files/main.rs) against the frozen files and the pinned public key or disposable public key. The checker requires exactly these five platforms and URLs under this tag’s release asset prefix. Each entry must name its own target's installer and its signature must verify for that file and version. Checker output stays separate and cannot select the publication candidate.

The manifest and its release notes are unsigned. Read the [trust limits](SECURITY.md#intended-behaviour),
including the staging window for privileged DEB and RPM installs.

### Create or replace the key

From the checkout root, replace the example path with an absolute path in a private folder
outside the checkout. The command runs inside `desktop/`, so a relative output path would
put the key there. Choose a password at the prompt.

```bash
pnpm --dir desktop exec tauri signer generate -w /absolute/private/folder/updater.key
```

1. Put the contents of `updater.key.pub` into `plugins.updater.pubkey` and review the matching SHA-256 pin of that exact string.
2. Put the contents of `updater.key` and the password into the `release` environment's secrets.
3. Keep `updater.key` and its password in a password manager. Then delete `updater.key` and `updater.key.pub`; the public key stays in `desktop/tauri.conf.json`.

There is one key, and an installed app trusts only the key it was built with. If the private key or its password is lost, or the key is changed, installed apps can't take any later update: everyone installs the next release by hand once, and it updates itself from then on. If the key leaks, make a new key, release with it, and tell people to install that release by hand. A leaked key alone delivers nothing: apps read `latest.json` only from this repository's GitHub Releases. Report a leak as [SECURITY.md](SECURITY.md) describes.
