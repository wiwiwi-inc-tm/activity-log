"""Reconcile a GitHub Release from one already verified, frozen candidate."""

import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from urllib.parse import urlencode

import release
from release_artifacts import (
    INPUT, MAIN, REPOSITORY, approved_input, check_commit, file_info, file_map, fingerprint,
    read_candidate, staged_record, unpack,
)
from release_assets import require


REMOTE = f"https://github.com/{REPOSITORY}.git"
RELEASES = f"repos/{REPOSITORY}/releases"


def git(*args):
    return release.output(
        "git", "-c", "credential.helper=", "-c", "credential.helper=!gh auth git-credential",
        "-c", "user.name=github-actions[bot]",
        "-c", "user.email=41898282+github-actions[bot]@users.noreply.github.com", *args,
    )


def remote_refs(approved):
    ref = approved["ref"]
    refs = {}
    for line in git("ls-remote", "--refs", REMOTE, ref, "refs/tags/v*").splitlines():
        sha, name = line.split("\t")
        refs[name] = sha
        tag = name.removeprefix("refs/tags/v")
        if re.fullmatch(release.VERSION, tag):
            require(release.version_parts(tag) <= release.version_parts(approved["version"]),
                    "A newer release tag already exists")
    return refs[ref], refs.get("refs/tags/" + approved["tag"])


def check_refs(approved):
    head, tag = remote_refs(approved)
    require(head == approved["base"] and tag is None, "Branch advanced or tag already exists")


def verify_pushed(approved, candidate, *, push=False):
    base, sha, tag = approved["base"], approved["sha"], approved["tag"]
    require(sha == base, "Only the reviewed main commit can be tagged")
    tag_ref = f"refs/tags/{tag}"
    message = f"Release {tag}\n\nCandidate {candidate['id']} SHA256 {fingerprint(candidate)}"
    head, existing = remote_refs(approved)
    if existing is None:
        require(push and head == base, "Main advanced or the release tag disappeared")
        git("tag", "-a", tag, sha, "-m", message)
        git("push", "--no-follow-tags", f"--force-with-lease={tag_ref}:", REMOTE,
            f"{tag_ref}:{tag_ref}")
        head, existing = remote_refs(approved)
    require(existing is not None, "Missing release tag")
    git("fetch", "--no-tags", REMOTE, MAIN, tag_ref)
    tag_object = git("cat-file", "tag", existing)
    header, _, annotation = tag_object.partition("\n\n")
    require(header.splitlines()[:3] == [f"object {sha}", "type commit", f"tag {tag}"]
            and annotation == message, "Tag does not bind this verified candidate")
    git("merge-base", "--is-ancestor", sha, head)


def pages(endpoint):
    data = json.loads(subprocess.check_output(
        ["gh", "api", "--paginate", "--slurp", endpoint + "?per_page=100"]
    ))
    require(isinstance(data, list) and data and all(isinstance(page, list) for page in data),
            "Missing GitHub response pages")
    return [item for page in data for item in page]


def mutate(method, endpoint, body):
    return json.loads(subprocess.check_output(
        ["gh", "api", "--method", method, endpoint, "--input", "-"],
        input=json.dumps(body).encode(),
    ))


def upload(release_id, path):
    endpoint = f"/{RELEASES}/{release_id}/assets?" + urlencode({"name": path.name})
    connection = http.client.HTTPSConnection("uploads.github.com", timeout=180)
    try:
        with path.open("rb") as payload:
            connection.request("POST", endpoint, body=payload, headers={
                "User-Agent": "activity-log-release",
                "Authorization": "Bearer " + os.environ["GH_TOKEN"],
                "Content-Type": "application/octet-stream",
                "Content-Length": str(path.stat().st_size),
            })
        with connection.getresponse() as response:
            require(response.status == 201, f"Asset upload failed (HTTP {response.status})")
    finally:
        connection.close()


def asset_digest(asset):
    digest = asset.get("digest")
    if digest is not None:
        return digest
    with tempfile.TemporaryFile() as temp:
        subprocess.run(["gh", "api", "-H", "Accept: application/octet-stream",
                        f"{RELEASES}/assets/{asset['id']}"], stdout=temp, check=True)
        require(temp.tell() == asset["size"], "Truncated release asset")
        temp.seek(0)
        return "sha256:" + hashlib.file_digest(temp, "sha256").hexdigest()


def missing_assets(release_id, files):
    missing = set(files)
    for asset in pages(f"{RELEASES}/{release_id}/assets"):
        name = asset["name"]
        require(name in missing and asset["state"] == "uploaded"
                and type(asset["id"]) is int and asset["id"] > 0,
                "Unexpected, duplicate or incomplete remote asset")
        expected = files[name]
        require(asset["size"] == expected["size"]
                and asset_digest(asset) == "sha256:" + expected["sha256"],
                f"Remote bytes disagree for {name}")
        missing.remove(name)
    return missing


def find_release(approved):
    matches = [r for r in pages(RELEASES) if r["tag_name"] == approved["tag"]]
    require(len(matches) <= 1, "Ambiguous release tag")
    if not matches:
        return None
    item, = matches
    require(type(item["id"]) is int and item["id"] > 0 and type(item["draft"]) is bool
            and item["target_commitish"] == approved["sha"] and item["prerelease"] is False,
            "Unexpected release identity")
    return item


def reconcile(approved, candidate, root):
    """Retry by reading the remote state again, including after a lost reply."""
    files = candidate["files"]
    require(file_map(root / "candidate") == files, "Candidate changed before publication")
    require(file_info(root / "release-input/notes.md") == approved["notes"], "Draft notes changed")
    verify_pushed(approved, candidate, push=True)
    item = find_release(approved)
    if item is None:
        tag = approved["tag"]
        created = mutate("POST", RELEASES, {
            "tag_name": tag, "name": tag, "target_commitish": approved["sha"], "draft": True,
            "body": (root / "release-input/notes.md").read_text(encoding="utf-8"),
        })
        item = find_release(approved)
        require(item and item["id"] == created["id"] and item["draft"], "Draft creation mismatch")
    require(item["draft"] or approved["draft"] == "false", "Expected an unpublished draft")
    release_id = item["id"]
    missing = missing_assets(release_id, files)
    require(item["draft"] or not missing, "Published release is incomplete")
    for name in sorted(missing):
        upload(release_id, root / "candidate" / name)

    def verify_remote(draft):
        current = find_release(approved)
        require(current and current["id"] == release_id and current["draft"] is draft,
                "Remote release changed")
        verify_pushed(approved, candidate)
        require(not missing_assets(release_id, files), "Incomplete remote release")

    verify_remote(item["draft"])
    if item["draft"] and approved["draft"] == "false":
        mutate("PATCH", f"{RELEASES}/{release_id}", {"draft": False})
        verify_remote(False)


def main(command):
    root = Path(os.environ["RUNNER_TEMP"])
    approved = approved_input()
    if command == "check-refs":
        return check_refs(approved)
    require(approved["ref"] == MAIN and approved["dry_run"] == "false",
            "Publication requires a live main dispatch")
    candidate = json.loads(os.environ["CANDIDATE"])
    if command == "validate":
        unpack(root / "input-zip", approved, INPUT, root / "release-input")
        check_commit(approved, root / "release-input")
        read_candidate(root, approved, staged_record(approved), candidate)
    elif command == "publish":
        reconcile(approved, candidate, root)
    else:
        raise SystemExit("Unknown publication phase")


if __name__ == "__main__":
    main(sys.argv[1])
