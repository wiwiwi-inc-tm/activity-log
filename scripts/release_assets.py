"""Stage desktop bundles and assemble the updater manifest for GitHub Releases."""

import argparse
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
# The updater's default `{os}-{arch}-{installer}` keys. No `{os}-{arch}` fallback: the plugin
# would hand it to any bundle of that platform, such as the AppImage to a deb install.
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


def manifest(staged, version, repository, notes_path):
    asset_prefix = f"https://github.com/{repository}/releases/download/v{version}/"
    platforms = {}
    for target, path in update_files(staged):
        sidecar = path.with_name(path.name + ".sig")
        signature = sidecar.read_text(encoding="utf-8").strip()
        if not signature:
            raise SystemExit(f"Missing signature in {sidecar.name}")
        platforms[target] = {"url": asset_prefix + path.name, "signature": signature}
    document = {"version": version}
    # The app shows the notes before the download; it reads a blank or missing value as none.
    notes = notes_path.read_text(encoding="utf-8").strip()
    if notes:
        document["notes"] = notes
    document["platforms"] = platforms
    (staged / "latest.json").write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")


def updater_public_key(config):
    return config.get("plugins", {}).get("updater", {}).get("pubkey")


SIGNER = ("pnpm", "--dir", "desktop", "exec", "tauri", "signer")
PRIVATE_KEY = "TAURI_SIGNING_PRIVATE_KEY"
PASSWORD = "TAURI_SIGNING_PRIVATE_KEY_PASSWORD"


def sign(staged, version, env):
    for _, path in update_files(staged):
        subprocess.run(
            [*SIGNER, "sign", "--app-version", version, str(path.resolve())],
            env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, check=True,
        )


def assemble(staged, version, repository, notes_path, checker, disposable_key):
    # Only the signer gets the secret pair; the checker cannot see it.
    private_key = os.environ.pop(PRIVATE_KEY, "")
    password = os.environ.pop(PASSWORD, "")
    if disposable_key is not None:
        public = disposable_key.with_suffix(".pub").read_text(encoding="utf-8").strip()
        env = {**os.environ, PRIVATE_KEY + "_PATH": str(disposable_key), PASSWORD: ""}
    else:
        if not private_key:
            raise SystemExit("The release environment is missing its updater signing key")
        public = updater_public_key(json.loads(TAURI_CONFIG.read_text(encoding="utf-8")))
        if not public:
            raise SystemExit(f"{TAURI_CONFIG} has no updater public key")
        env = {**os.environ, PRIVATE_KEY: private_key, PASSWORD: password}
    sign(staged, version, env)
    manifest(staged, version, repository, notes_path)
    command = [
        str(checker), "--manifest", str(staged / "latest.json"), "--dir", str(staged),
        "--pubkey", public,
    ]
    with (staged / "update-check.txt").open("w", encoding="utf-8") as output:
        subprocess.run(command, stdout=output, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    staging = commands.add_parser("stage")
    staging.add_argument("--bundles", type=Path, required=True)
    assembly = commands.add_parser("assemble")
    assembly.add_argument("--repository", required=True)
    assembly.add_argument("--notes", type=Path, required=True)
    assembly.add_argument("--checker", type=Path, required=True)
    assembly.add_argument("--disposable-key", type=Path)
    for command in commands.choices.values():
        command.add_argument("--staged", type=Path, required=True)
        command.add_argument("--version", required=True)
    args = parser.parse_args()

    try:
        if args.command == "stage":
            stage(args.bundles, args.staged, args.version)
        else:
            assemble(
                args.staged, args.version, args.repository, args.notes, args.checker,
                args.disposable_key,
            )
    except (
        OSError, EOFError, KeyError, tarfile.TarError, plistlib.InvalidFileException,
        subprocess.CalledProcessError,
    ) as error:
        raise SystemExit(str(error)) from None


if __name__ == "__main__":
    main()
