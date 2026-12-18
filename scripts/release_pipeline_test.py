"""Synthetic transports and release hosts for release:check. No network or Git writes."""

import base64
import contextlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import warnings
import zipfile

import release_artifacts as artifacts
import release_assets as assets
import release_pr
import release_publish as publish


VERSION = "1.2.3"
SHA = "a" * 40
BASE = "b" * 40


def archive(root, role, files):
    directory = root / (role + "-zip")
    directory.mkdir(exist_ok=True)
    file = directory / "download"
    with zipfile.ZipFile(file, "w") as stream:
        for name, data in files.items():
            stream.writestr(name, data)
    return artifacts.file_info(file)["sha256"]


def candidate_files():
    return {name: name.encode() for name in assets.names(VERSION).values()}


class ArtifactTest(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.dict(os.environ, {
            "GITHUB_REPOSITORY": artifacts.REPOSITORY, "GITHUB_EVENT_NAME": "workflow_dispatch",
            "GITHUB_RUN_ID": "42", "GITHUB_RUN_ATTEMPT": "3", "GITHUB_REF": artifacts.MAIN,
            "GITHUB_SHA": BASE, "WORKFLOW_SHA": BASE, "DRY_RUN": "false", "DRAFT": "false",
            "WORKFLOW_REF": f"{artifacts.REPOSITORY}/.github/workflows/release.yml@{artifacts.MAIN}",
        }, clear=True))
        self.approved = dict(role="input", run="42", attempt="1", id="1", sha=SHA, base=BASE,
                             tag="v" + VERSION, version=VERSION, ref=artifacts.MAIN,
                             digest="d" * 64, section=artifacts.fingerprint("Changes"))
        self.parents = {}
        for index, role in enumerate(artifacts.BUILD_ROLES, 2):
            self.parents[role] = dict(role=role, run="42", attempt="2" if role == "windows" else "1",
                                      id=str(index), sha=SHA, digest="c" * 64,
                                      input=artifacts.fingerprint(self.approved))

    def test_require_exact_dispatch_and_main_or_branch_dry_run(self):
        artifacts.check_dispatch()
        for key, value in [("GITHUB_REPOSITORY", "other/project"), ("GITHUB_EVENT_NAME", "push"),
                           ("WORKFLOW_SHA", SHA), ("WORKFLOW_REF", "other")]:
            with patch.dict(os.environ, {key: value}), self.assertRaises(SystemExit):
                artifacts.check_dispatch()
        for ref in ("refs/tags/main", "refs/heads/Main", "refs/heads/feature"):
            with patch.dict(os.environ, {
                "GITHUB_REF": ref, "WORKFLOW_REF": os.environ["WORKFLOW_REF"].replace(artifacts.MAIN, ref),
            }):
                with self.assertRaises(SystemExit):
                    artifacts.check_dispatch()
                with patch.dict(os.environ, DRY_RUN="true"):
                    if ref == "refs/heads/feature":
                        artifacts.check_dispatch()
                    else:
                        with self.assertRaises(SystemExit):
                            artifacts.check_dispatch()

    def test_partial_rerun_keeps_only_compatible_receipts(self):
        def read(records):
            os.environ["BUILDS"] = json.dumps({k: json.dumps(v) for k, v in records.items()})
            return artifacts.build_receipts(self.approved)

        self.assertEqual(read(self.parents), self.parents)
        for key, value in [("role", "checker"), ("id", "3"), ("id", "4junk"), ("attempt", "4"),
                           ("attempt", "0"), ("sha", BASE), ("digest", ""), ("run", "41"),
                           ("input", artifacts.fingerprint(dict(self.approved, id="99")))]:
            with self.subTest(key=key), self.assertRaises(SystemExit):
                read(self.parents | {"linux": self.parents["linux"] | {key: value}})
        with self.assertRaises(SystemExit):
            read({"linux": self.parents["linux"]})

    def test_local_preparation_signs_and_only_pushes_a_new_release_branch(self):
        repo = self.root / "repo"
        repo.mkdir()
        (repo / "Cargo.lock").write_text("before")
        with (
            patch("subprocess.run"),
            patch("subprocess.check_output", return_value=f"v{VERSION}\n"),
            patch("release_pr.check_lock"),
            patch("release_pr.output", side_effect=[
                BASE, '[workspace.package]\nversion="1.0.0"', "test-token", "", "",
                BASE + "\trefs/heads/main", "", SHA, "true", "PR",
            ]) as command,
        ):
            release_pr.prepare(self.root, VERSION)
        calls = [call.args for call in command.call_args_list]
        self.assertIn(("commit", "-S", "-m", f"chore(release): v{VERSION}"),
                      [args[3:] for args in calls])
        ref = f"refs/heads/release/v{VERSION}"
        self.assertEqual([args[3:] for args in calls if "push" in args], [
            ("push", "--no-follow-tags", f"--force-with-lease={ref}:", "origin", f"HEAD:{ref}")
        ])
        self.assertEqual(calls[-1][:3], ("gh", "pr", "create"))
        self.assertIn(f"release/v{VERSION}", calls[-1])

    def test_only_a_verified_merged_release_pr_supplies_main_notes(self):
        directory = self.root / "release-input"
        directory.mkdir()
        pr = dict(merged_at="today", merge_commit_sha=BASE, base=dict(ref="main"),
                  head=dict(ref=f"release/v{VERSION}", repo=dict(full_name=artifacts.REPOSITORY)))
        section = f"## [{VERSION}] - 2026-12-18\n\n### Features\n\n- One change\n"
        with (
            contextlib.chdir(self.root),
            patch.dict(os.environ, VERSION=""),
            patch("release.check_versions", return_value=VERSION),
        ):
            Path("CHANGELOG.md").write_text("# Changelog\n\n" + section + "\n## [1.0.0] - earlier\n")
            for verified, pulls in [
                ("false", [pr]), ("true", []), ("true", [dict(pr, merged_at=None)]),
                ("true", [dict(pr, merge_commit_sha=SHA)]),
                ("true", [dict(pr, head=pr["head"] | {"ref": "feature"})]),
            ]:
                with patch("release.output", side_effect=["v1.0.0", verified, json.dumps(pulls)]), \
                        self.assertRaises(SystemExit):
                    artifacts.reviewed_input(directory)
            self.assertFalse((directory / "notes.md").exists())
            with patch("release.output", side_effect=["v1.0.0", "true", json.dumps([pr])]):
                artifacts.reviewed_input(directory)
            self.assertEqual((directory / "changelog.md").read_text(), section)
            self.assertEqual((directory / "notes.md").read_text(), f"{artifacts.release.DRAFT_PREAMBLE}\n\n{section}")
            with self.assertRaises(SystemExit):
                artifacts.release.reviewed_section("1.0.0")

    def test_main_bundle_must_match_dispatch_and_reviewed_notes(self):
        directory = self.root / "release-input"
        directory.mkdir()
        with patch("subprocess.run"), patch("release.output", side_effect=[BASE, SHA, BASE]), \
                self.assertRaisesRegex(SystemExit, "reviewed single-parent"):
            artifacts.check_commit(self.approved, directory)
        manifest = '[workspace.package]\nversion = "1.0.0"\n'
        diff = b":000000 100644 old new A\0CHANGELOG.md\0"
        section = f"## [{VERSION}] - 2026-12-18\n\n- Reviewed\n"
        approved = dict(self.approved, sha=BASE)
        with (
            contextlib.chdir(self.root),
            patch("subprocess.run"),
            patch("release.output", side_effect=[BASE, BASE, SHA] * 2),
            patch("subprocess.check_output", side_effect=[
                diff, manifest.encode(), b"old lock", manifest.replace("1.0.0", VERSION).encode(), b"new lock"
            ] * 2),
            patch("release.check_versions", return_value=VERSION),
            patch("release_artifacts.check_lock"),
        ):
            Path("CHANGELOG.md").write_text(section)
            for notes in [section, "Changed\n"]:
                (directory / "changelog.md").write_text(notes)
                (directory / "notes.md").write_text(f"{artifacts.release.DRAFT_PREAMBLE}\n\n{notes}")
                with self.assertRaisesRegex(SystemExit, "reviewed text") if notes != section else contextlib.nullcontext():
                    artifacts.check_commit(approved, directory)

    def test_prepared_tree_rejects_another_parent_path_or_mode(self):
        approved = dict(self.approved, ref="refs/heads/feature", dry_run="true")
        directory = self.root
        status = b":100644 100644 old new M\0"
        for parent, changes in [
            (BASE + " " + SHA, b""), (BASE, status + b"scripts/release.py\0"),
            (BASE, b":100644 120000 old new T\0Cargo.lock\0"),
        ]:
            with (
                patch("subprocess.run"),
                patch("release.output", side_effect=[BASE, SHA, parent]),
                patch("subprocess.check_output", return_value=changes),
                self.assertRaises(SystemExit),
            ):
                artifacts.check_commit(approved, directory)

    def test_prepared_tree_accepts_only_the_expected_manifest_on_the_dispatch_base(self):
        self.approved.update(ref="refs/heads/feature", dry_run="true")
        manifest = 'version = "1.2.3"\n'
        notes = "Changes\n"
        (self.root / "changelog.md").write_text(notes)
        (self.root / "notes.md").write_text(f"{artifacts.release.DRAFT_PREAMBLE}\n\n{notes}")
        diff = b":100644 100644 old new M\0Cargo.toml\0:000000 100644 old new A\0CHANGELOG.md\0"
        lock = self.root / "Cargo.lock"
        lock.write_text("before")
        (self.root / "Cargo.toml").write_text(manifest)
        with (
            patch("subprocess.run"),
            patch("release.output", side_effect=[BASE, SHA, BASE, BASE, SHA, BASE, SHA]),
            patch("subprocess.check_output", side_effect=[diff, manifest.encode(), b"after", diff, b"wrong"]),
            patch("release.check_versions", return_value="1.0.0"),
            patch("release.versioned_manifest", return_value=manifest),
            contextlib.chdir(self.root),
            patch("release_artifacts.check_lock") as check_lock,
        ):
            artifacts.check_commit(self.approved, self.root)
            check_lock.assert_called_once_with("before", "after", "1.0.0", VERSION)
            with self.assertRaisesRegex(SystemExit, "manifest"):
                artifacts.check_commit(self.approved, self.root)
            with self.assertRaisesRegex(SystemExit, "base checkout"):
                artifacts.check_commit(self.approved, self.root)

    def test_lock_normalization_permits_only_local_version_changes(self):
        local = "".join(
            f'[[package]]\nname = "{name}"\nversion = "1.0.0"\n'
            for name in ("core", "cli", "api", "activity-log-desktop")
        )
        external = '[[package]]\nname="dep"\nsource="registry"\nversion="1.0.0"\nchecksum="abc"\n'
        after = local.replace("1.0.0", VERSION) + external
        artifacts.check_lock(local + external, after, "1.0.0", VERSION)
        for changed in [after.replace("abc", "def"), after.replace("1.0.0", VERSION), local + external]:
            with self.assertRaises(SystemExit):
                artifacts.check_lock(local + external, changed, "1.0.0", VERSION)

    def test_raw_digest_and_strict_archive_member_set(self):
        root = self.root
        digest = archive(root, "input", {"safe": b"data"})
        record = {"digest": digest}

        def unpack():
            artifacts.unpack(root / "input-zip", record, {"safe": 4}, root / "out")

        archive(root, "input", {"safe": b"fake"})
        with self.assertRaises(SystemExit):
            unpack()
        for files in ({"../safe": b"x"}, {"safe": b"12345"}, {"safe": b"ok", "SAFE": b"extra"}):
            record["digest"] = archive(root, "input", files)
            with self.assertRaises(SystemExit):
                unpack()
        for kind in ("duplicate", "link", "nul"):
            path = root / "input-zip/download"
            with warnings.catch_warnings(), zipfile.ZipFile(path, "w") as stream:
                warnings.simplefilter("ignore", UserWarning)
                if kind == "duplicate":
                    stream.writestr("safe", b"x")
                    stream.writestr("safe", b"y")
                elif kind == "link":
                    info = zipfile.ZipInfo("safe")
                    info.external_attr = (stat.S_IFLNK | 0o777) << 16
                    stream.writestr(info, b"dest")
                else:
                    stream.writestr("safe!tail", b"x")
            if kind == "nul":
                path.write_bytes(path.read_bytes().replace(b"safe!tail", b"safe\0tail"))
            record["digest"] = artifacts.file_info(path)["sha256"]
            with self.assertRaises(SystemExit):
                unpack()
        self.assertFalse((root / "out").exists())

    def freeze(self, checker=b"#!/bin/sh\nexit 0\n"):
        root = self.root
        self.approved["digest"] = archive(root, "input", {
            "changelog.md": b"Changes\n", "notes.md": b"Notes", "release.bundle": b"test",
        })
        for parent in self.parents.values():
            parent["input"] = artifacts.fingerprint(self.approved)
        self.parents["checker"]["digest"] = archive(root, "checker", {"check-update-files": checker})
        files = candidate_files()
        os.environ.update(ARTIFACT_ID="7", ARTIFACT_DIGEST=archive(root, "stage", files))
        stage_dir = root / "stage"
        stage_dir.mkdir()
        for name, data in files.items():
            (stage_dir / name).write_bytes(data)
        staged = artifacts.receipt("stage", self.approved, parents=self.parents,
                                   files=artifacts.file_map(stage_dir))
        os.environ["STAGED"] = artifacts.compact(staged)
        self.assertEqual(artifacts.staged_record(self.approved), staged)
        signed = {"stage": artifacts.fingerprint(staged), "attempt": "3", "signatures": {
            name: base64.b64encode(name.encode()).decode() for name in assets.targets(VERSION)
        }}
        self.enterContext(patch("release_artifacts.public_key", return_value="approved"))
        os.environ["SIGNED"] = artifacts.compact(signed)
        artifacts.make_candidate(root, self.approved, staged)
        folder = root / "candidate"
        final = {path.name: path.read_bytes() for path in folder.iterdir()}
        self.assertEqual(set(final), set(files) | {"latest.json"})
        os.environ.update(ARTIFACT_ID="8", ARTIFACT_DIGEST=archive(root, "candidate", final))
        summary = root / "summary"
        output = root / "output"
        os.environ.update(GITHUB_STEP_SUMMARY=str(summary), GITHUB_OUTPUT=str(output))
        artifacts.record_files("candidate", "candidate", self.approved, folder, signed=signed)
        candidate = json.loads(output.read_text().removeprefix("candidate="))
        self.assertIn(artifacts.fingerprint(candidate), summary.read_text())
        self.assertEqual(candidate["files"], artifacts.file_map(folder))
        os.environ["CANDIDATE"] = artifacts.compact(candidate)
        shutil.rmtree(folder)
        return staged, candidate, final

    def test_altered_installer_manifest_and_dmg_cannot_reach_checker(self):
        staged, candidate, files = self.freeze()
        for name in files:
            with self.subTest(name=name), self.assertRaises(SystemExit):
                digest = archive(self.root, "candidate", files | {name: b"replaced"})
                artifacts.read_candidate(self.root, self.approved, staged, dict(candidate, digest=digest))
            shutil.rmtree(self.root / "candidate")
        for change in ({"public": "substituted"}, {"stage": "0" * 64}):
            with self.assertRaises(SystemExit):
                artifacts.signed_files(self.approved, staged, candidate["signed"] | change)

    @unittest.skipIf(os.name == "nt", "Linux release checker")
    def test_checker_gets_no_secret_or_output_and_cannot_replace_the_frozen_bytes(self):
        staged, candidate, _ = self.freeze(b"""#!/bin/sh
test -z "$TAURI_SIGNING_PRIVATE_KEY$GH_TOKEN$GITHUB_OUTPUT" || exit 3
test "$6" = approved || exit 4
echo '::set-output name=candidate::forged'
echo tampered > latest.json
""")
        os.environ.update(TAURI_SIGNING_PRIVATE_KEY="sentinel", GH_TOKEN="sentinel",
                          GITHUB_OUTPUT=str(self.root / "forged"))
        artifacts.verify(self.root, self.approved, staged)
        self.assertFalse((self.root / "forged").exists())
        self.assertIn("forged", (self.root / "update-check.txt").read_text())
        self.assertNotEqual(artifacts.file_map(self.root / "candidate"), candidate["files"])
        shutil.rmtree(self.root / "candidate")
        artifacts.read_candidate(self.root, self.approved, staged, candidate)
        self.assertEqual(artifacts.file_map(self.root / "candidate"), candidate["files"])

    @unittest.skipIf(os.name == "nt", "Linux release checker")
    def test_failed_checker_blocks_verification(self):
        staged, _, _ = self.freeze(b"#!/bin/sh\nexit 17\n")
        with self.assertRaises(subprocess.CalledProcessError) as error:
            artifacts.verify(self.root, self.approved, staged)
        self.assertEqual(error.exception.returncode, 17)


class PublicationTest(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        directory = self.root / "candidate"
        directory.mkdir()
        for name, data in (candidate_files() | {"latest.json": b"fixture"}).items():
            (directory / name).write_bytes(data)
        notes = self.root / "release-input/notes.md"
        notes.parent.mkdir()
        notes.write_text("Notes")
        self.approved = dict(tag="v" + VERSION, sha=SHA, base=SHA, draft="false",
                             notes=artifacts.file_info(notes))
        self.candidate = dict(id="8", files=artifacts.file_map(directory))
        self.releases = []
        self.remote = {}
        self.effects = []
        self.lose = None
        self.enterContext(patch("release_publish.pages", side_effect=self.pages))
        self.enterContext(patch("release_publish.mutate", side_effect=self.mutate))
        self.enterContext(patch("release_publish.upload", side_effect=self.upload))

    def pages(self, endpoint):
        return self.releases if endpoint == publish.RELEASES else list(self.remote.values())

    def effect(self, name):
        self.effects.append(name)
        if self.lose == name:
            self.lose = None
            raise TimeoutError()

    def mutate(self, method, endpoint, body):
        if method == "POST":
            self.releases.append(dict(body, id=1, prerelease=False))
        else:
            self.assertEqual(endpoint, publish.RELEASES + "/1")
            self.releases[0].update(body)
        self.effect(method)
        return self.releases[0]

    def upload(self, release_id, path):
        self.assertEqual(release_id, 1)
        self.assertNotIn(path.name, self.remote)
        info = artifacts.file_info(path)
        self.remote[path.name] = dict(name=path.name, size=info["size"], state="uploaded",
                                      id=len(self.remote) + 1, digest="sha256:" + info["sha256"])
        self.effect(path.name)

    def run_publish(self):
        publish.reconcile(self.approved, self.candidate, self.root)

    def test_lost_replies_resume_without_duplicate_mutations(self):
        with patch("release_publish.verify_pushed"):
            for phase in ("POST", "latest.json", "PATCH"):
                self.lose = phase
                with self.assertRaises(TimeoutError):
                    self.run_publish()
            self.run_publish()
            self.assertCountEqual(self.effects, ["POST", *self.candidate["files"], "PATCH"])
            self.assertEqual(len(self.releases), 1)
            self.assertFalse(self.releases[0]["draft"])

    def test_existing_draft_or_public_mismatch_never_clobbers_or_publishes(self):
        with patch("release_publish.verify_pushed"):
            self.approved["draft"] = "true"
            self.run_publish()
            self.assertTrue(self.releases[0]["draft"])
            self.remote["latest.json"]["digest"] = "sha256:" + "f" * 64
            self.approved["draft"] = "false"
            effects = self.effects.copy()
            for draft in (True, False):
                self.releases[0]["draft"] = draft
                with self.assertRaises(SystemExit):
                    self.run_publish()
                self.assertEqual(self.effects, effects)

    def test_missing_server_digest_requires_the_downloaded_bytes(self):
        with patch("release_publish.verify_pushed"):
            self.approved["draft"] = "true"
            self.run_publish()
            item = self.remote["latest.json"]
            del item["digest"]

            def download(command, *, stdout, check):
                self.assertEqual(command[-1], f"{publish.RELEASES}/assets/{item['id']}")
                self.assertTrue(check)
                stdout.write(payload)

            with patch("subprocess.run", side_effect=download):
                payload = b"fixture"
                self.run_publish()
                self.approved["draft"] = "false"
                for payload in (b"changed", b"short"):
                    with self.assertRaises(SystemExit):
                        self.run_publish()
                    self.assertTrue(self.releases[0]["draft"])

    def test_change_during_publication_is_detected_by_the_postcheck(self):
        def changed(method, endpoint, body):
            reply = self.mutate(method, endpoint, body)
            if method == "PATCH":
                self.remote["latest.json"]["digest"] = "sha256:" + "0" * 64
            return reply

        with (
            patch("release_publish.verify_pushed"),
            patch("release_publish.mutate", side_effect=changed),
            self.assertRaisesRegex(SystemExit, "Remote bytes"),
        ):
            self.run_publish()
        self.assertFalse(self.releases[0]["draft"])

    def test_changed_local_bytes_stop_before_push(self):
        (self.root / "candidate/latest.json").write_bytes(b"wrong")
        with patch("release_publish.verify_pushed") as push, self.assertRaises(SystemExit):
            self.run_publish()
        push.assert_not_called()
        self.assertEqual(self.effects, [])

    def test_an_unmerged_commit_or_advanced_main_cannot_be_tagged(self):
        for base, head in [(BASE, BASE), (SHA, BASE)]:
            with (
                patch("release_publish.remote_refs", return_value=(head, None)),
                patch("release_publish.git") as git,
                self.assertRaises(SystemExit),
            ):
                publish.verify_pushed(dict(self.approved, base=base), self.candidate, push=True)
            git.assert_not_called()

    def test_tag_binds_original_candidate_after_lost_push(self):
        remote = [SHA, None]
        tag = None
        pushes = []

        def git(command, *args):
            nonlocal tag
            if command == "tag":
                tag = f"object {SHA}\ntype commit\ntag v{VERSION}\ntagger test\n\n{args[-1]}"
            if command == "push":
                pushes.append(args)
                remote[:] = [SHA, "d" * 40]
                raise TimeoutError()
            if command == "cat-file":
                return tag

        with patch("release_publish.remote_refs", return_value=remote), patch("release_publish.git", git):
            with self.assertRaises(TimeoutError):
                publish.verify_pushed(self.approved, self.candidate, push=True)
            publish.verify_pushed(self.approved, self.candidate, push=True)
            with self.assertRaises(SystemExit):
                publish.verify_pushed(self.approved, dict(self.candidate, id="9"), push=True)
            self.assertEqual(len(pushes), 1)
            ref = f"refs/tags/v{VERSION}"
            self.assertEqual(pushes[0], ("--no-follow-tags", f"--force-with-lease={ref}:",
                                         publish.REMOTE, f"{ref}:{ref}"))
