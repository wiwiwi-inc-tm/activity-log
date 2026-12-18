"""Prepare one signed release PR locally without touching the maintainer's checkout."""

import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

from release import output, version_parts
from release_artifacts import REPOSITORY, check_lock
from release_assets import require


def prepare(directory, version):
    repo = directory / "repo"
    subprocess.run(["gh", "repo", "clone", REPOSITORY, str(repo), "--", "--branch", "main",
                    "--single-branch"], check=True)

    def git(*args):
        return output("git", "-C", str(repo), *args)

    before = (repo / "Cargo.lock").read_text(encoding="utf-8")
    current = git("rev-parse", "HEAD")
    original = tomllib.loads(git("show", "HEAD:Cargo.toml"))["workspace"]["package"]["version"]
    token = output("gh", "auth", "token", "--hostname", "github.com")
    # Give git-cliff the maintainer's GitHub metadata access only during preparation.
    tag = subprocess.check_output(
        [sys.executable, "-B", Path(__file__).with_name("release.py"), "prepare", "--version", version,
         "--notes", str(directory / "notes.md"), "--changelog", str(directory / "section.md")],
        cwd=repo, encoding="utf-8", env=dict(os.environ, GITHUB_REPO=REPOSITORY, GITHUB_TOKEN=token),
    ).strip()
    if not tag:
        print("No pending release.")
        return
    require(tag.startswith("v"), "Expected a release tag")
    version_parts(tag[1:])
    branch = f"release/{tag}"
    ref = f"refs/heads/{branch}"
    title = f"chore(release): {tag}"

    check_lock(before, (repo / "Cargo.lock").read_text(encoding="utf-8"), original, tag[1:])
    git("add", "--", "Cargo.toml", "Cargo.lock", "CHANGELOG.md")
    git("commit", "-S", "-m", title)
    require(git("ls-remote", "origin", "refs/heads/main").split()[0] == current,
            "main advanced during preparation. Run again from the new head.")
    git("push", "--no-follow-tags", f"--force-with-lease={ref}:", "origin", f"HEAD:{ref}")
    sha = git("rev-parse", "HEAD")
    verified = output("gh", "api", f"repos/{REPOSITORY}/commits/{sha}",
                      "--jq", ".commit.verification.verified")
    require(verified == "true", f"GitHub could not verify the signature on {branch}")
    print(output("gh", "pr", "create", "--repo", REPOSITORY, "--head", branch, "--base", "main",
                 "--title", title, "--body", f"Review the version and changelog for {tag}. "
                 "After squash merge and green Linux CI, dispatch Release on main."))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", default="")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        prepare(Path(work), args.version)
