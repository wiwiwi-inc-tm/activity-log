"""The fixed distribution set and the five Tauri updater targets."""

import base64
import hashlib
from itertools import pairwise
import json
from pathlib import Path
import plistlib
import re
import stat
import struct
import subprocess
import tarfile


TAURI_CONFIG = Path("desktop/tauri.conf.json")
# The installed app trusts exactly one public key. Rotation requires manual reinstallation.
PUBLIC_KEY_SHA256 = "1b43547e5def51eb6cc3fc8688f00b193b90ae04828119622fc239689a3bee38"
# Source paths are relative to target/release/bundle (the common upload root).
ASSETS = {
    "windows": {"nsis/Activity Log_{v}_x64-setup.exe": "windows-x86_64-nsis"},
    "macos": {
        "dmg/Activity Log_{v}_aarch64.dmg": None,
        "macos/Activity Log.app.tar.gz": "darwin-aarch64-app",
    },
    "linux": {
        "appimage/Activity Log_{v}_amd64.AppImage": "linux-x86_64-appimage",
        "deb/Activity Log_{v}_amd64.deb": "linux-x86_64-deb",
        "rpm/Activity Log-{v}-1.x86_64.rpm": "linux-x86_64-rpm",
    },
}


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def public_key():
    updater = json.loads(TAURI_CONFIG.read_bytes())["plugins"]["updater"]
    public = updater["pubkey"]
    require(updater["requireSignedVersion"] is True, "Unsigned versions are disabled")
    require(hashlib.sha256(public.encode()).hexdigest() == PUBLIC_KEY_SHA256, "Updater key changed")
    for path in TAURI_CONFIG.parent.glob("tauri.*.conf.json"):
        overlay = json.loads(path.read_bytes()).get("plugins", {}).get("updater", {})
        require(not {"pubkey", "requireSignedVersion"}.intersection(overlay), "Updater trust override")
    return public


def names(version):
    return {
        source.format(v=version): (
            f"Activity-Log_{version}_aarch64.app.tar.gz" if target == "darwin-aarch64-app"
            else Path(source).name.format(v=version).replace(" ", "-")
        )
        for group in ASSETS.values() for source, target in group.items()
    }


def targets(version):
    files = names(version)
    return {
        files[source.format(v=version)]: target
        for group in ASSETS.values() for source, target in group.items() if target
    }


def check_app_archive(path, version):
    bundle = path.name.removesuffix(".tar.gz")
    with tarfile.open(path, "r:gz") as archive:
        members = {}
        total = 0
        for member in archive:
            total += member.size
            require(total <= 2**31 and len(members) < 20000, "Oversized app bundle")
            name = member.name.rstrip("/") if member.isdir() else member.name
            parts = name.split("/")
            require(
                name not in members and (member.isfile() or member.isdir())
                and parts[0] == bundle and all(part not in ("", ".", "..") for part in parts),
                "Unexpected app bundle member",
            )
            members[name] = member

        # Sorting with the separator puts a parent directly before its first descendant.
        for name, following in pairwise(sorted(members, key=lambda name: name + "/")):
            require(
                members[name].isdir() or not following.startswith(name + "/"),
                "App bundle file used as a directory",
            )

        def read_member(name, size):
            member = members[f"{bundle}/Contents/{name}"]
            require(member.isfile(), f"{path.name}: expected a regular file for {name}")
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

        macos = f"{bundle}/Contents/MacOS"
        for name in (bundle, f"{bundle}/Contents", macos, f"{macos}/{executable}"):
            if name in members:
                require(members[name].mode & stat.S_IXUSR, f"{path.name}: missing owner execute bit on {name}")


def check_bundle(path, version):
    with path.open("rb") as stream:
        header = stream.read(20)
        if path.suffix == ".dmg":
            stream.seek(-512, 2)
            valid = stream.read(4) == b"koly"
        elif path.suffix == ".exe":
            valid = header.startswith(b"MZ")
        elif path.suffix == ".AppImage":
            valid = (header[:6] == b"\x7fELF\x02\x01" and header[8:11] == b"AI\x02"
                     and header[18:20] == b"\x3e\x00")
        elif path.suffix == ".deb":
            metadata = [
                subprocess.check_output(["dpkg-deb", "--field", path, field], text=True).strip()
                for field in ("Package", "Version", "Architecture")
            ]
            valid = metadata == ["activity-log", version, "amd64"]
        elif path.suffix == ".rpm":
            metadata = subprocess.check_output(
                ["rpm", "-qp", "--queryformat", "%{NAME} %{VERSION} %{RELEASE} %{ARCH}", path],
                text=True,
            )
            valid = metadata == f"activity-log {version} 1 x86_64"
        else:
            check_app_archive(path, version)
            return
    require(valid, f"Unexpected installer format or metadata for {path.name}")


def stage(bundles, staged, version):
    assets = names(version)
    actual = {p.relative_to(bundles).as_posix() for p in bundles.rglob("*") if not p.is_dir()}
    require(actual == assets.keys(), "Expected the six versioned desktop bundles")
    for source in assets:
        path = bundles / source
        require(not path.is_symlink() and path.is_file() and path.stat().st_size, "Invalid bundle")
        check_bundle(path, version)
    staged.mkdir()
    for source, name in assets.items():
        (bundles / source).rename(staged / name)


def manifest(version, repository, notes, signatures):
    prefix = f"https://github.com/{repository}/releases/download/v{version}/"
    platforms = {}
    files = targets(version)
    require(signatures.keys() == files.keys(), "Expected exactly five signatures")
    for name, target in files.items():
        signature = signatures[name]
        require(0 < len(signature) <= 8192 and base64.b64decode(signature, validate=True),
                f"Missing signature for {name}")
        platforms[target] = {"url": prefix + name, "signature": signature}
    document = {"version": version}
    if notes.strip():
        document["notes"] = notes.strip()
    document["platforms"] = platforms
    return (json.dumps(document, indent=2) + "\n").encode()
