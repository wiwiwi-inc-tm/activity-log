"""Stage desktop bundles and assemble the keyed manifest for GitHub Releases."""

import argparse
import base64
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import struct
import subprocess
import tarfile


TAURI_CONFIG = Path("desktop/tauri.conf.json")
# A published tag goes here only when its embedded updater key is no longer supported.
UNSUPPORTED_RELEASES = frozenset()
# The DMG is a manual installer. The app archive is the macOS update payload.
ASSETS = (
    ("*-setup.exe", "windows-x86_64-nsis"),
    ("*.dmg", None),
    ("*.app.tar.gz", "darwin-aarch64-app"),
    ("*.AppImage", "linux-x86_64-appimage"),
    ("*.deb", "linux-x86_64-deb"),
    ("*.rpm", "linux-x86_64-rpm"),
)


def one(directory, pattern):
    matches = list(directory.rglob(pattern))
    if len(matches) != 1 or not matches[0].is_file():
        raise SystemExit(f"Expected exactly one {pattern} file in {directory}")
    return matches[0]


def check_app_archive(path, version):
    bundle = path.name.removesuffix(".tar.gz")
    with tarfile.open(path, "r:gz") as archive:
        def read_member(name, size):
            member = archive.getmember(f"{bundle}/Contents/{name}")
            if not member.isfile():
                raise SystemExit(f"{path.name}: expected a regular file for {name}")
            with archive.extractfile(member) as stream:
                return stream.read(size)

        info = plistlib.loads(read_member("Info.plist", 1024 * 1024))
        if info.get("CFBundleShortVersionString") != version:
            raise SystemExit(f"{path.name}: expected CFBundleShortVersionString {version}")
        if info.get("CFBundleIdentifier") != "com.activitylog.desktop":
            raise SystemExit(f"{path.name}: unexpected CFBundleIdentifier")
        executable = info["CFBundleExecutable"]
        if (
            not isinstance(executable, str)
            or not re.fullmatch(r"[\w.-]+", executable)
            or executable in (".", "..")
        ):
            raise SystemExit(f"{path.name}: invalid CFBundleExecutable")
        header = read_member(f"MacOS/{executable}", 8)
        # Little-endian, thin MH_MAGIC_64 and CPU_TYPE_ARM64.
        if header != struct.pack("<II", 0xFEEDFACF, 0x0100000C):
            raise SystemExit(f"{path.name}: expected a thin arm64 Mach-O executable")


def stage(bundles, staged, version):
    assets = []
    for pattern, _ in ASSETS:
        source = one(bundles, pattern)
        name = source.name.replace(" ", "-")
        if pattern == "*.app.tar.gz":
            check_app_archive(source, version)
            name = f"Activity-Log_{version}_aarch64.app.tar.gz"
        else:
            # Tauri uses name-version-release.arch.rpm or name_version_arch.ext.
            delimiter = "-" if pattern == "*.rpm" else "_"
            parts = name.rsplit(delimiter, 2)
            if len(parts) != 3 or parts[1] != version:
                raise SystemExit(f"{source.name}: expected filename version {version}")
        if not re.fullmatch(r"[A-Za-z0-9._-]+", name) or ".." in name:
            raise SystemExit(f"{source.name}: unsafe release asset name")
        assets.append((source, name))
    staged.mkdir()
    for source, name in assets:
        shutil.move(source, staged / name)


def update_files(staged):
    for pattern, target in ASSETS:
        if target is not None:
            yield target, one(staged, pattern)


def manifest(staged, version, repository, key_ids):
    if not key_ids or any(not re.fullmatch(r"[0-9A-F]{16}", kid) for kid in key_ids):
        raise SystemExit("Expected at least one 16-digit uppercase updater key ID")
    asset_prefix = f"https://github.com/{repository}/releases/download/v{version}/"
    platforms = {}
    for target, path in update_files(staged):
        for kid in key_ids:
            sidecar = path.with_name(f"{path.name}.{kid}.sig")
            signature = sidecar.read_text(encoding="utf-8").strip()
            if not signature:
                raise SystemExit(f"Missing signature in {sidecar.name}")
            platforms[f"{target}-{kid}"] = {"url": asset_prefix + path.name, "signature": signature}
    document = {"version": version, "platforms": platforms}
    (staged / "latest.json").write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")


def minisign_record(encoded):
    return base64.b64decode(base64.b64decode(encoded, validate=True).splitlines()[1], validate=True)


def key_id(public_key):
    try:
        record = minisign_record(public_key)
        if len(record) == 42 and record[:2] == b"Ed":
            return f"{int.from_bytes(record[2:10], 'little'):016X}"
    except (ValueError, TypeError, IndexError):
        pass
    raise SystemExit("Invalid Tauri updater public key")


def updater_public_key(config):
    return config.get("plugins", {}).get("updater", {}).get("pubkey")


SIGNER = ("pnpm", "--dir", "desktop", "exec", "tauri", "signer")
PRIVATE_KEY = "TAURI_SIGNING_PRIVATE_KEY"
PASSWORD = "TAURI_SIGNING_PRIVATE_KEY_PASSWORD"


def published_keys(repository, current):
    keys = {key_id(current): current}
    releases = subprocess.check_output(
        ["gh", "api", "--paginate", "--slurp", f"repos/{repository}/releases?per_page=100"],
    )
    for page in json.loads(releases):
        for release in page:
            tag = release["tag_name"]
            if release["draft"] or not release["published_at"] or tag in UNSUPPORTED_RELEASES:
                continue
            commit = subprocess.check_output(
                ["git", "rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}"], text=True,
            ).strip()
            if not subprocess.check_output(["git", "ls-tree", commit, "--", str(TAURI_CONFIG)]):
                continue
            config = json.loads(subprocess.check_output(["git", "show", f"{commit}:{TAURI_CONFIG}"]))
            public = updater_public_key(config)
            if public is not None:
                kid = key_id(public)
                prior = keys.setdefault(kid, public)
                if minisign_record(prior) != minisign_record(public):
                    raise SystemExit(f"Conflicting published updater keys with ID {kid}")
    return keys


def sign(staged, version, env, allowed_ids):
    for _, path in update_files(staged):
        subprocess.run(
            [*SIGNER, "sign", "--app-version", version, str(path.resolve())],
            env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, check=True,
        )
        sidecar = path.with_name(path.name + ".sig")
        record = minisign_record(sidecar.read_bytes().strip())
        kid = f"{int.from_bytes(record[2:10], 'little'):016X}"
        if kid not in allowed_ids:
            raise SystemExit(f"Signature for {path.name} uses unexpected key ID {kid}")
        allowed_ids = {kid}
        sidecar.rename(path.with_name(f"{path.name}.{kid}.sig"))


def assemble(staged, version, repository, checker, disposable_key):
    # Keep both secret pairs out of GitHub and Git subprocesses, and pass one pair at a time.
    current_key = os.environ.pop(PRIVATE_KEY, "")
    current_password = os.environ.pop(PASSWORD, "")
    previous_key = os.environ.pop(PRIVATE_KEY + "_PREVIOUS", "")
    previous_password = os.environ.pop(PASSWORD + "_PREVIOUS", "")
    if disposable_key is not None:
        public = disposable_key.with_suffix(".pub").read_text(encoding="utf-8").strip()
        keys = {key_id(public): public}
        env = {**os.environ, PRIVATE_KEY + "_PATH": str(disposable_key), PASSWORD: ""}
        sign(staged, version, env, set(keys))
    else:
        if not current_key:
            raise SystemExit("The release environment is missing its updater signing key")
        current = updater_public_key(json.loads(TAURI_CONFIG.read_text(encoding="utf-8")))
        current_id = key_id(current)
        keys = published_keys(repository, current)
        os.environ.pop("GH_TOKEN", None)
        env = {**os.environ, PRIVATE_KEY: current_key, PASSWORD: current_password}
        sign(staged, version, env, {current_id})
        if previous_key:
            sign(
                staged, version, {**os.environ, PRIVATE_KEY: previous_key, PASSWORD: previous_password},
                set(keys) - {current_id},
            )
    manifest(staged, version, repository, keys)
    command = [str(checker), "--manifest", str(staged / "latest.json"), "--dir", str(staged)]
    for public in keys.values():
        command.extend(("--trusted-key", public))
    with (staged / "update-check.txt").open("w", encoding="utf-8") as output:
        subprocess.run(command, stdout=output, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    staging = commands.add_parser("stage")
    staging.add_argument("--bundles", type=Path, required=True)
    for name in ("manifest", "assemble"):
        command = commands.add_parser(name)
        command.add_argument("--repository", required=True)
    commands.choices["manifest"].add_argument("--key-id", action="append", required=True)
    commands.choices["assemble"].add_argument("--checker", type=Path, required=True)
    commands.choices["assemble"].add_argument("--disposable-key", type=Path)
    for command in commands.choices.values():
        command.add_argument("--staged", type=Path, required=True)
        command.add_argument("--version", required=True)
    args = parser.parse_args()

    try:
        if args.command == "stage":
            stage(args.bundles, args.staged, args.version)
        elif args.command == "manifest":
            manifest(args.staged, args.version, args.repository, args.key_id)
        else:
            assemble(args.staged, args.version, args.repository, args.checker, args.disposable_key)
    except (
        OSError, EOFError, KeyError, tarfile.TarError, plistlib.InvalidFileException,
        subprocess.CalledProcessError,
    ) as error:
        raise SystemExit(str(error)) from None


if __name__ == "__main__":
    main()
