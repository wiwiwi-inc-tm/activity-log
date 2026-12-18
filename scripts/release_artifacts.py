"""Receipts for one release. An upstream job may have succeeded on an earlier attempt."""

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tomllib
import zipfile

import release
from release_assets import ASSETS, manifest, names, public_key, require, stage


REPOSITORY = "wiwiwi-inc-tm/activity-log"
MAIN = "refs/heads/main"
MAX_INSTALLER = 1024**3
MAX_TEXT = 2**20
INPUT = {"release.bundle": 2**31, "changelog.md": MAX_TEXT, "notes.md": MAX_TEXT}
BUILD_ROLES = ("linux", "macos", "windows", "checker")


def compact(data):
    return json.dumps(data, sort_keys=True, separators=(",", ":"))


def fingerprint(record):
    return hashlib.sha256(compact(record).encode()).hexdigest()


def emit(name, value):
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        print(f"{name}={compact(value)}", file=output)


def check_dispatch():
    env = os.environ
    ref = env["GITHUB_REF"]
    require(
        env["GITHUB_REPOSITORY"] == REPOSITORY and env["GITHUB_EVENT_NAME"] == "workflow_dispatch"
        and env["WORKFLOW_REF"] == f"{REPOSITORY}/.github/workflows/release.yml@{ref}"
        and env["WORKFLOW_SHA"] == env["GITHUB_SHA"]
        and env["DRY_RUN"] in ("true", "false") and env["DRAFT"] in ("true", "false")
        and ref.startswith("refs/heads/")
        and (ref == MAIN or (ref.lower() != MAIN and env["DRY_RUN"] == "true")),
        "Release requires main or a branch dry run from its own workflow",
    )


def check_receipt(record, role, approved=None):
    require(
        record["role"] == role and record["run"] == os.environ["GITHUB_RUN_ID"]
        and re.fullmatch(r"[1-9][0-9]*", record["attempt"])
        and int(record["attempt"]) <= int(os.environ["GITHUB_RUN_ATTEMPT"])
        and re.fullmatch(r"[1-9][0-9]*", record["id"]) and int(record["id"]) < 2**53
        and re.fullmatch(r"[0-9a-f]{64}", record["digest"])
        and re.fullmatch(r"[0-9a-f]{40}", record["sha"]),
        f"Invalid {role} artifact receipt",
    )
    if approved is not None:
        require(record["sha"] == approved["sha"] and record["input"] == fingerprint(approved)
                and int(record["attempt"]) >= int(approved["attempt"]),
                f"Wrong release input for {role}")


def approved_input():
    approved = json.loads(os.environ["APPROVED"])
    check_receipt(approved, "input")
    require(approved["base"] == os.environ["GITHUB_SHA"]
            and approved["ref"] == os.environ["GITHUB_REF"]
            and os.environ["GITHUB_REPOSITORY"] == REPOSITORY,
            "Release belongs to another dispatch")
    release.version_parts(approved["version"])
    return approved


def receipt(role, approved, **fields):
    record = dict(role=role, run=os.environ["GITHUB_RUN_ID"], attempt=os.environ["GITHUB_RUN_ATTEMPT"],
                  id=os.environ["ARTIFACT_ID"], digest=os.environ["ARTIFACT_DIGEST"],
                  sha=approved["sha"], input=fingerprint(approved), **fields)
    check_receipt(record, role, approved)
    return record


def file_info(path):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, "Expected a regular release file")
    with path.open("rb") as stream:
        return {"size": info.st_size, "sha256": hashlib.file_digest(stream, "sha256").hexdigest()}


def unpack(directory, record, limits, destination):
    # The download action supplies one raw file. Its filename is not an identity.
    archive, = directory.iterdir()
    require(file_info(archive)["sha256"] == record["digest"], "Artifact digest mismatch")
    with zipfile.ZipFile(archive) as source:
        entries = source.infolist()
        require(sorted(item.orig_filename for item in entries) == sorted(limits),
                "Unexpected or duplicate archive members")
        for item in entries:
            mode = stat.S_IFMT(item.external_attr >> 16)
            require(item.orig_filename == item.filename and mode in (0, stat.S_IFREG)
                    and not item.external_attr & 0x10 and not item.flag_bits & 1
                    and item.compress_type in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED)
                    and 0 <= item.file_size <= limits[item.filename],
                    "Invalid release archive member")
        for item in entries:
            path = destination / item.filename
            path.parent.mkdir(parents=True, exist_ok=True)
            with source.open(item) as src, path.open("xb") as dst:
                shutil.copyfileobj(src, dst, length=1024**2)
                require(dst.tell() == item.file_size, "Truncated release member")


def check_lock(before, after, current, version):
    original = tomllib.loads(before)
    local = set()
    for package in original["package"]:
        if "source" not in package:
            require(package["version"] == current, "Unexpected local package version")
            local.add(package["name"])
            package["version"] = version
    require(local == {"core", "cli", "api", "activity-log-desktop"}, "Unexpected workspace members")
    for package in original["package"]:
        for index, dep in enumerate(package.get("dependencies", [])):
            name, _, resolved = dep.partition(" ")
            if name in local and resolved == current:
                package["dependencies"][index] = f"{name} {version}"
    require(original == tomllib.loads(after), "Release changed locked dependencies")


def check_commit(approved, directory):
    base, sha, version = approved["base"], approved["sha"], approved["version"]
    require(release.output("git", "rev-parse", "HEAD") == base, "Wrong release base checkout")
    subprocess.run(["git", "fetch", "--no-tags", directory / "release.bundle", "HEAD"], check=True)
    require(release.output("git", "rev-parse", "FETCH_HEAD") == sha, "Prepared SHA mismatch")
    parent = release.output("git", "show", "-s", "--format=%P", sha)
    reviewed = approved["ref"] == MAIN
    if reviewed:
        require(sha == base and re.fullmatch(r"[a-f0-9]{40}", parent),
                "Expected the reviewed single-parent commit on main")
        require(release.check_versions() == version, "Incorrect reviewed version")
    else:
        require(approved["dry_run"] == "true" and parent == base, "Expected a branch dry run")
    changes = subprocess.check_output(
        ["git", "diff-tree", "-r", "--raw", "--no-renames", "-z", parent, sha]
    ).split(b"\0")
    require(changes.pop() == b"", "Incomplete prepared diff")
    for status, path in zip(changes[::2], changes[1::2], strict=True):
        require(path in (b"Cargo.lock", b"Cargo.toml", b"CHANGELOG.md")
                and (status.startswith(b":100644 100644 ") or
                     (path == b"CHANGELOG.md" and status.startswith(b":000000 100644 "))),
                "Release modified an unexpected path or file type")
    if reviewed:
        require(b"CHANGELOG.md" in changes[1::2], "Release PR must update CHANGELOG.md")
        manifest = subprocess.check_output(["git", "show", f"{parent}:Cargo.toml"]).decode()
        current = tomllib.loads(manifest)["workspace"]["package"]["version"]
        require(release.version_parts(current) <= release.version_parts(version),
                "Release decreased the workspace version")
        before = subprocess.check_output(["git", "show", f"{parent}:Cargo.lock"]).decode()
    else:
        manifest = release.MANIFEST.read_text(encoding="utf-8")
        current = release.check_versions()
        before = Path("Cargo.lock").read_text(encoding="utf-8")
    require(subprocess.check_output(["git", "show", f"{sha}:Cargo.toml"])
            == release.versioned_manifest(version, manifest).encode(), "Unexpected workspace manifest")
    check_lock(before,
               subprocess.check_output(["git", "show", f"{sha}:Cargo.lock"]).decode(),
               current, version)
    notes = (directory / "changelog.md").read_text(encoding="utf-8")
    if reviewed:
        require(notes == release.reviewed_section(version), "Release notes differ from reviewed text")
    require((directory / "notes.md").read_text(encoding="utf-8") == f"{release.DRAFT_PREAMBLE}\n\n{notes}",
            "Release notes disagree with the changelog section")


def reviewed_input(directory):
    sha = os.environ["GITHUB_SHA"]
    version = release.check_versions()
    require(os.environ["VERSION"] in ("", version), "Choose the version in the release PR")
    release.next_version(version, version)
    endpoint = f"repos/{REPOSITORY}/commits/{sha}"
    verified = release.output("gh", "api", endpoint, "--jq", ".commit.verification.verified")
    require(verified == "true", "Release commit needs a verified signature")
    pulls = json.loads(release.output("gh", "api", f"{endpoint}/pulls"))
    require(any(pr["merged_at"] and pr["merge_commit_sha"] == sha and pr["base"]["ref"] == "main"
                and pr["head"]["repo"] and pr["head"]["repo"]["full_name"] == REPOSITORY
                and pr["head"]["ref"] == f"release/v{version}" for pr in pulls),
            "Run pnpm release:pr and merge the signed release PR before dispatching Release")
    section = release.reviewed_section(version)
    (directory / "changelog.md").write_text(section, encoding="utf-8")
    (directory / "notes.md").write_text(f"{release.DRAFT_PREAMBLE}\n\n{section}", encoding="utf-8")
    print(f"v{version}")


def validate(root):
    check_dispatch()
    prepared = json.loads(os.environ["PREPARED"])
    check_receipt(prepared, "input")
    version = prepared["tag"].removeprefix("v")
    release.version_parts(version)
    require(prepared["tag"] == f"v{version}"
            and release.next_version(release.check_versions(), os.environ["VERSION"]) == version,
            "Incorrect version for release base")
    prepared.update(base=os.environ["GITHUB_SHA"], ref=os.environ["GITHUB_REF"], version=version,
                    dry_run=os.environ["DRY_RUN"], draft=os.environ["DRAFT"])
    unpack(root / "input-zip", prepared, INPUT, root / "release-input")
    check_commit(prepared, root / "release-input")
    release.check_updater_config()
    public_key()
    prepared["notes"] = file_info(root / "release-input/notes.md")
    section = (root / "release-input/changelog.md").read_text(encoding="utf-8").strip()
    prepared["section"] = fingerprint(section)
    emit("approved", prepared)
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as out:
        print("mode=main" if prepared["ref"] == MAIN else "mode=disposable", file=out)


def build_receipts(approved):
    builds = json.loads(os.environ["BUILDS"])
    require(set(builds) == set(BUILD_ROLES), "Incomplete build matrix")
    parents = {role: json.loads(builds[role]) for role in BUILD_ROLES}
    for role, record in parents.items():
        check_receipt(record, role, approved)
    require(len({record["id"] for record in parents.values()}) == len(parents), "Repeated build ID")
    return parents


def stage_files(root, approved):
    parents = build_receipts(approved)
    for role, record in parents.items():
        if role != "checker":
            limits = {name.format(v=approved["version"]): MAX_INSTALLER for name in ASSETS[role]}
            unpack(root / f"{role}-zip", record, limits, root / "bundles")
    stage(root / "bundles", root / "staged", approved["version"])
    emit("parents", parents)


def file_map(directory):
    return {path.name: file_info(path) for path in directory.iterdir()}


def record_files(output, role, approved, directory, **parents):
    files = file_map(directory)
    expected = set(names(approved["version"]).values())
    if role == "candidate":
        expected.add("latest.json")
    require(files.keys() == expected, "Unexpected release file set")
    record = receipt(role, approved, files=files, **parents)
    emit(output, record)
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
        print(f"### {role} for {approved['tag']} at `{record['sha']}`", file=summary)
        print(f"Artifact {record['id']} from run {record['run']} attempt {record['attempt']}\n", file=summary)
        print(f"Archive SHA-256 `{record['digest']}`  ", file=summary)
        print(f"Record SHA-256 `{fingerprint(record)}`\n", file=summary)
        for name, info in sorted(files.items()):
            print(f"- `{info['sha256']}` `{name}` ({info['size']} bytes)", file=summary)


def staged_record(approved):
    record = json.loads(os.environ["STAGED"])
    check_receipt(record, "stage", approved)
    require(record["files"].keys() == set(names(approved["version"]).values()),
            "Incorrect staged set")
    require(set(record["parents"]) == set(BUILD_ROLES), "Incomplete stage parents")
    for role, parent in record["parents"].items():
        check_receipt(parent, role, approved)
        require(int(parent["attempt"]) <= int(record["attempt"]), "Build postdates stage")
    return record


def signed_files(approved, staged, signed):
    require(signed["stage"] == fingerprint(staged)
            and int(staged["attempt"]) <= int(signed["attempt"]) <= int(os.environ["GITHUB_RUN_ATTEMPT"]),
            "Wrong signed input")
    if approved["ref"] == MAIN:
        require("public" not in signed, "Unexpected public key override")
        return public_key()
    require(approved["dry_run"] == "true" and signed["public"], "Missing disposable public key")
    return signed["public"]


def make_candidate(root, approved, staged):
    signed = json.loads(os.environ["SIGNED"])
    signed_files(approved, staged, signed)
    output = root / "candidate"
    unpack(root / "stage-zip", staged, dict.fromkeys(staged["files"], MAX_INSTALLER), output)
    require(file_map(output) == staged["files"], "Changed staged bytes")
    unpack(root / "input-zip", approved, INPUT, root / "release-input")
    notes = (root / "release-input/changelog.md").read_text(encoding="utf-8")
    require(fingerprint(notes.strip()) == approved["section"], "Unapproved release notes")
    data = manifest(approved["version"], REPOSITORY, notes, signed["signatures"])
    require(len(data) <= MAX_TEXT, "Oversized manifest")
    (output / "latest.json").write_bytes(data)


def read_candidate(root, approved, staged, candidate):
    check_receipt(candidate, "candidate", approved)
    public = signed_files(approved, staged, candidate["signed"])
    require(int(candidate["signed"]["attempt"]) <= int(candidate["attempt"]), "Stale candidate")
    limits = dict.fromkeys(staged["files"], MAX_INSTALLER) | {"latest.json": MAX_TEXT}
    output = root / "candidate"
    unpack(root / "candidate-zip", candidate, limits, output)
    actual = file_map(output)
    require(actual == candidate["files"], "Changed candidate bytes")
    del actual["latest.json"]
    require(actual == staged["files"], "Changed installer or DMG")
    data = (output / "latest.json").read_bytes()
    notes = json.loads(data).get("notes", "")
    require(fingerprint(notes) == approved["section"], "Unapproved release notes")
    require(data == manifest(approved["version"], REPOSITORY, notes, candidate["signed"]["signatures"]),
            "Unapproved manifest")
    return public


def verify(root, approved, staged):
    candidate = json.loads(os.environ["CANDIDATE"])
    public = read_candidate(root, approved, staged, candidate)
    checker = staged["parents"]["checker"]
    unpack(root / "checker-zip", checker, {"check-update-files": MAX_INSTALLER}, root / "checker")
    binary = root / "checker/check-update-files"
    binary.chmod(0o500)
    output = root / "candidate"
    # This job has no outputs. Keep arbitrary checker output out of workflow commands.
    with (root / "update-check.txt").open("xb") as log:
        subprocess.run(
            [binary, "--manifest", output / "latest.json", "--dir", output, "--pubkey", public],
            cwd=output, env={}, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
            check=True, timeout=300,
        )


def main(command):
    root = Path(os.environ["RUNNER_TEMP"])
    if command == "reviewed":
        return reviewed_input(root / "release-input")
    if command == "validate":
        return validate(root)
    approved = approved_input()
    if command == "input":
        require(approved["sha"] == os.environ["RELEASE_SHA"], "Wrong release SHA")
        unpack(root / "input-zip", approved, INPUT, root / "release-input")
    elif command in BUILD_ROLES:
        emit(command, receipt(command, approved))
    elif command == "parents":
        build_receipts(approved)
    elif command == "stage":
        stage_files(root, approved)
    elif command == "record-stage":
        record_files("staged", "stage", approved, root / "staged", parents=json.loads(os.environ["PARENTS"]))
    elif command == "combine":
        make_candidate(root, approved, staged_record(approved))
    elif command == "record-candidate":
        record_files("candidate", "candidate", approved, root / "candidate", signed=json.loads(os.environ["SIGNED"]))
    elif command == "verify":
        verify(root, approved, staged_record(approved))
    else:
        raise SystemExit("Unknown release phase")


if __name__ == "__main__":
    main(sys.argv[1])
