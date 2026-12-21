import base64
import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import plistlib
import shutil
import struct
import subprocess
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import release
import release_assets
from release_pipeline_test import ArtifactTest, PublicationTest


GITHUB_ENV = {"GITHUB_TOKEN": "test-token", "GITHUB_REPO": "example/project"}


class CliffTest(unittest.TestCase):
    def test_version_bump_stays_offline_with_github_configured(self):
        with (
            patch.dict(os.environ, GITHUB_ENV, clear=True),
            patch("release.output", return_value="v1.0.0"),
            patch("release.subprocess.run") as run,
        ):
            run.return_value.stdout = "v1.0.1\n"
            self.assertEqual(release.next_version("1.0.0", None), "1.0.1")
            self.assertIn("--offline", run.call_args.args[0])
            self.assertNotIn("GITHUB_TOKEN", run.call_args.kwargs["env"])

    def test_authenticated_failure_stops_the_release(self):
        with (
            patch("release.subprocess.run", side_effect=subprocess.CalledProcessError(1, "git-cliff")),
            self.assertRaisesRegex(SystemExit, "git-cliff failed with GitHub metadata"),
        ):
            release.cliff("--context", github_token="test-token")


class CommandTest(unittest.TestCase):
    def setUp(self):
        directory = self.enterContext(tempfile.TemporaryDirectory())
        self.enterContext(contextlib.chdir(directory))
        self.enterContext(patch.dict(os.environ, {}, clear=True))
        self.enterContext(patch("sys.stdout", new_callable=io.StringIO))
        self.enterContext(patch("release.check_versions", return_value="1.0.0"))
        self.enterContext(patch("release.next_version", return_value="1.1.0"))

    def command(self, *args):
        with patch("sys.argv", ["release.py", *args]):
            release.main()

    def test_github_fetch_requires_both_environment_variables(self):
        for env in ({}, {"GITHUB_TOKEN": "test-token"}, {"GITHUB_REPO": "example/project"}, GITHUB_ENV):
            with (
                self.subTest(variables=tuple(env)),
                patch.dict(os.environ, env, clear=True),
                patch("release.subprocess.run") as run,
            ):
                run.return_value.stdout = "[]"
                self.command("preview")
                first, *renders = run.call_args_list
                if env == GITHUB_ENV:
                    self.assertIn("--context", first.args[0])
                    self.assertEqual(first.kwargs["env"]["GITHUB_TOKEN"], "test-token")
                    render, = renders
                    self.assertIn("--from-context", render.args[0])
                    self.assertNotIn("GITHUB_TOKEN", render.kwargs["env"])
                else:
                    self.assertIn("--offline", first.args[0])
                    self.assertNotIn("GITHUB_TOKEN", first.kwargs["env"])
                    self.assertEqual(renders, [])

    def test_prepare_requires_token_in_github_actions(self):
        with (
            patch.dict(os.environ, {"GITHUB_ACTIONS": "true", "GITHUB_REPO": "example/project"}),
            patch("release.cliff") as cliff,
            self.assertRaisesRegex(SystemExit, "requires GITHUB_TOKEN and GITHUB_REPO"),
        ):
            self.command("prepare", "--notes", "notes.md", "--changelog", "section.md")
        cliff.assert_not_called()

    def test_context_fetch_failure_leaves_release_files_untouched(self):
        paths = (Path("notes.md"), Path("section.md"), release.CHANGELOG, release.MANIFEST)
        for path in paths:
            path.write_text(path.name, encoding="utf-8")
        with (
            patch.dict(os.environ, GITHUB_ENV),
            patch("release.cliff", side_effect=SystemExit("git-cliff failed with GitHub metadata")),
            self.assertRaisesRegex(SystemExit, "git-cliff failed with GitHub metadata"),
        ):
            self.command("prepare", "--notes", "notes.md", "--changelog", "section.md")
        for path in paths:
            self.assertEqual(path.read_text(encoding="utf-8"), path.name)

    def prepare(self, section):
        releases = [
            {"version": "v1.1.0", "commits": [{"remote": {"username": "octocat"}}]},
            {"version": "v1.0.0", "commits": []},
        ]
        with (
            patch.dict(os.environ, GITHUB_ENV),
            patch("release.cliff", side_effect=[json.dumps(releases), section]) as cliff,
            patch("release.write_version"),
        ):
            self.command("prepare", "--notes", "notes.md", "--changelog", "section.md")
        return releases, cliff

    def test_prepare_renders_all_outputs_from_one_context(self):
        releases, cliff = self.prepare("new notes")
        fetch, notes = cliff.call_args_list
        self.assertEqual(fetch.args, ("--tag", "v1.1.0", "--context"))
        self.assertEqual(fetch.kwargs["github_token"], "test-token")
        self.assertEqual(notes.args, ("--from-context", "-", "--strip", "all"))
        self.assertEqual(json.loads(notes.kwargs["context"]), releases[:1])
        self.assertFalse(release.CHANGELOG.exists())
        self.assertEqual(
            Path("notes.md").read_text(encoding="utf-8"), f"{release.DRAFT_PREAMBLE}\n\nnew notes\n",
        )
        # The updater's notes are the section alone, without the draft's preamble.
        self.assertEqual(Path("section.md").read_text(encoding="utf-8"), "new notes\n")

    def test_prepare_writes_a_blank_changelog_for_an_empty_section(self):
        self.prepare("")
        self.assertEqual(Path("section.md").read_text(encoding="utf-8"), "\n")

    def test_offline_changelog_preserves_existing_github_data(self):
        for data in (
            "- Add an endpoint *(abc1234)* by @octocat\n",
            "- Add an endpoint *(abc1234)* in [#12](https://github.com/example/project/pull/12)\n",
            "### New contributors\n",
            "[Full changelog](https://github.com/example/project/compare/v1.0.0...v1.1.0)\n",
        ):
            with self.subTest(data=data), patch("release.cliff") as cliff:
                release.CHANGELOG.write_text(data, encoding="utf-8")
                with self.assertRaisesRegex(SystemExit, "Set GITHUB_REPO .* and GITHUB_TOKEN"):
                    self.command("changelog")
                cliff.assert_not_called()
                self.assertEqual(release.CHANGELOG.read_text(encoding="utf-8"), data)


class AssetsTest(unittest.TestCase):
    FILES = {
        "windows-x86_64-nsis": "Activity-Log_1.2.3_x64-setup.exe",
        "darwin-aarch64-app": "Activity-Log_1.2.3_aarch64.app.tar.gz",
        "linux-x86_64-appimage": "Activity-Log_1.2.3_amd64.AppImage",
        "linux-x86_64-deb": "Activity-Log_1.2.3_amd64.deb",
        "linux-x86_64-rpm": "Activity-Log-1.2.3-1.x86_64.rpm",
    }
    PREFIX = "https://github.com/example/project/releases/download/v1.2.3/"

    def setUp(self):
        def metadata(command, **_):
            if command[0] == "rpm":
                return "activity-log 1.2.3 1 x86_64"
            return {"Package": "activity-log", "Version": "1.2.3", "Architecture": "amd64"}[command[-1]]

        self.enterContext(patch("release_assets.subprocess.check_output", side_effect=metadata))
        self.signatures = {name: base64.b64encode(name.encode()).decode() for name in self.FILES.values()}

    def write_bundles(self, *, version="1.2.3", identifier="com.activitylog.desktop", cpu=0x0100000C,
                      mode=0o755, extra=(), archive_format=tarfile.DEFAULT_FORMAT):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.bundles = root / "desktop-builds"
        self.bundles.mkdir()
        self.staged = root / "stage"
        files = {
            "nsis/Activity Log_1.2.3_x64-setup.exe": b"MZ",
            "dmg/Activity Log_1.2.3_aarch64.dmg": b"koly" + bytes(508),
            "appimage/Activity Log_1.2.3_amd64.AppImage":
                bytes.fromhex("7f454c4602010000414902") + bytes(7) + bytes.fromhex("3e00"),
            "deb/Activity Log_1.2.3_amd64.deb": b"deb",
            "rpm/Activity Log-1.2.3-1.x86_64.rpm": b"rpm",
        }
        for name, data in files.items():
            path = self.bundles / name
            path.parent.mkdir()
            path.write_bytes(data)
        (self.bundles / "macos").mkdir()

        plist = plistlib.dumps({
            "CFBundleShortVersionString": version,
            "CFBundleIdentifier": identifier,
            "CFBundleExecutable": "activity-log",
        })
        app = self.bundles / "macos/Activity Log.app.tar.gz"
        with tarfile.open(app, "w:gz", format=archive_format) as archive:
            for member in extra:
                archive.addfile(member)
            for path, data, permissions in (
                ("Info.plist", plist, 0o644),
                ("MacOS/activity-log", struct.pack("<II", 0xFEEDFACF, cpu), mode),
            ):
                member = tarfile.TarInfo(f"Activity Log.app/Contents/{path}")
                member.mode = permissions
                member.size = len(data)
                archive.addfile(member, io.BytesIO(data))

    @staticmethod
    def directory(name, mode=0o755):
        member = tarfile.TarInfo(name)
        member.type = tarfile.DIRTYPE
        member.mode = mode
        return member

    def assert_rejected(self, reason=None, **fields):
        self.write_bundles(**fields)

        def contents():
            return {p: p.read_bytes() for p in self.bundles.rglob("*") if p.is_file()}

        before = contents()
        self.assertEqual(len(before), 6)
        with self.assertRaises(SystemExit) as failure:
            release_assets.stage(self.bundles, self.staged, "1.2.3")
        self.assertFalse(self.staged.exists())
        self.assertEqual(contents(), before)
        if reason is not None:
            self.assertRegex(str(failure.exception), reason)

    def test_bad_app_bundle_is_refused_before_any_assets_move(self):
        for field, reason in (
            ({"version": "1.2.2"}, "CFBundleShortVersionString"),
            ({"identifier": "org.example.app"}, "CFBundleIdentifier"),
            ({"cpu": 0x01000007}, "thin arm64 Mach-O"),
        ):
            with self.subTest(field=field):
                self.assert_rejected(reason, **field)

    def test_owner_must_be_able_to_reach_and_execute_the_app_binary(self):
        for mode in (0o644, 0o655):
            with self.subTest(mode=oct(mode)):
                self.assert_rejected(mode=mode)
        for name in ("Activity Log.app", "Activity Log.app/Contents", "Activity Log.app/Contents/MacOS"):
            with self.subTest(directory=name):
                self.assert_rejected(extra=[self.directory(name, 0o655)])

    def test_ambiguous_app_paths_are_refused(self):
        root = "Activity Log.app/Contents/"
        for path in ("Resources//icon", "Resources/./icon", "Resources/../icon", "Info.plist"):
            with self.subTest(path=path):
                self.assert_rejected(extra=[tarfile.TarInfo(root + path)])
        for paths in (("A", "A-b", "A/sub/file"), ("A/sub/file", "A-b", "A")):
            with self.subTest(paths=paths):
                self.assert_rejected(extra=[tarfile.TarInfo(root + path) for path in paths])

    def test_gnu_long_directories_allow_trailing_slashes_but_not_duplicates(self):
        name = "Activity Log.app/Contents/Resources/" + "a" * 100
        self.assert_rejected(
            archive_format=tarfile.GNU_FORMAT,
            extra=[self.directory(name + "/"), self.directory(name + "//")],
        )
        self.write_bundles(mode=0o700, archive_format=tarfile.GNU_FORMAT, extra=[
            self.directory("Activity Log.app/Contents/MacOS/", 0o700),
            self.directory(name + "//"),
        ])
        original = (self.bundles / "macos/Activity Log.app.tar.gz").read_bytes()
        release_assets.stage(self.bundles, self.staged, "1.2.3")
        self.assertEqual((self.staged / self.FILES["darwin-aarch64-app"]).read_bytes(), original)

    def test_other_bundles_still_require_the_tag_version_in_the_filename(self):
        self.write_bundles()
        bundle = self.bundles / "rpm/Activity Log-1.2.3-1.x86_64.rpm"
        bundle.rename(bundle.with_name("Activity Log-1.2.2-1.x86_64.rpm"))
        with self.assertRaises(SystemExit):
            release_assets.stage(self.bundles, self.staged, "1.2.3")
        self.assertFalse(self.staged.exists())

    def test_stages_exactly_six_platform_files(self):
        self.write_bundles()
        release_assets.stage(self.bundles, self.staged, "1.2.3")
        self.assertEqual(
            {path.name for path in self.staged.iterdir()},
            {*self.FILES.values(), "Activity-Log_1.2.3_aarch64.dmg"},
        )

    def test_refuses_wrong_magic_or_package_metadata(self):
        self.write_bundles()
        nsis, = self.bundles.rglob("*.exe")
        nsis.write_bytes(b"bad")
        with self.assertRaises(SystemExit):
            release_assets.stage(self.bundles, self.staged, "1.2.3")
        nsis.write_bytes(b"MZ")
        with patch("release_assets.subprocess.check_output", return_value="arm64"), self.assertRaises(SystemExit):
            release_assets.stage(self.bundles, self.staged, "1.2.3")

    def manifest(self, notes):
        return json.loads(release_assets.manifest("1.2.3", "example/project", notes, self.signatures))

    def test_manifest_has_the_default_platform_keys_and_the_notes(self):
        self.assertEqual(self.manifest("### Features\n\n- Add an endpoint\n"), {
            "version": "1.2.3",
            "notes": "### Features\n\n- Add an endpoint",
            # Only `{os}-{arch}-{installer}`: an `{os}-{arch}` key would reach every bundle.
            "platforms": {
                target: {"url": self.PREFIX + name, "signature": self.signatures[name]}
                for target, name in self.FILES.items()
            },
        })

    def test_manifest_leaves_out_blank_notes(self):
        for notes in ("", "\n", "  \n\t\n"):
            with self.subTest(notes=notes):
                self.assertNotIn("notes", self.manifest(notes))

    def test_manifest_refuses_a_missing_or_empty_signature(self):
        name = self.FILES["linux-x86_64-deb"]
        self.signatures[name] = ""
        with self.assertRaises(SystemExit):
            self.manifest("")
        del self.signatures[name]
        with self.assertRaises(SystemExit):
            self.manifest("")


class UpdaterConfigTest(unittest.TestCase):
    def setUp(self):
        directory = self.enterContext(tempfile.TemporaryDirectory())
        self.enterContext(contextlib.chdir(directory))
        self.config = release_assets.TAURI_CONFIG
        self.config.parent.mkdir()
        self.overlay = self.config.with_name("tauri.release.conf.json")
        self.write(self.overlay, {"bundle": {"createUpdaterArtifacts": True}})

    def write(self, path, config):
        path.write_text(json.dumps(config), encoding="utf-8")

    def test_check_requires_signed_versions(self):
        updater = {"pubkey": "key", "requireSignedVersion": True}
        config = {"plugins": {"updater": updater}}
        self.write(self.config, config)
        release.check_updater_config()
        for value in (False, None):
            with self.subTest(requireSignedVersion=value):
                updater["requireSignedVersion"] = value
                self.write(self.config, config)
                with self.assertRaisesRegex(SystemExit, "must require a signed updater version"):
                    release.check_updater_config()

    def test_public_key_is_pinned_before_signing_and_overlays_cannot_replace_it(self):
        updater = {"pubkey": "fixture", "requireSignedVersion": True}
        self.write(self.config, {"plugins": {"updater": updater}})
        with self.assertRaisesRegex(SystemExit, "key changed"):
            release_assets.public_key()
        with patch("release_assets.PUBLIC_KEY_SHA256", hashlib.sha256(b"fixture").hexdigest()):
            self.assertEqual(release_assets.public_key(), "fixture")
            for override in ({"pubkey": "other"}, {"requireSignedVersion": False}):
                self.write(self.overlay, {"plugins": {"updater": override}})
                with self.assertRaisesRegex(SystemExit, "override"):
                    release_assets.public_key()

    def test_only_the_release_overlay_can_create_updater_artifacts(self):
        self.write(self.config, {"plugins": {"updater": {"pubkey": "key", "requireSignedVersion": True}}})
        self.write(self.config.with_name("tauri.windows.conf.json"), {
            "bundle": {"createUpdaterArtifacts": False},
        })
        with self.assertRaisesRegex(SystemExit, "Only .*tauri.release.conf.json can set createUpdaterArtifacts"):
            release.check_updater_config()


class TemplateTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not shutil.which("git-cliff"):
            message = "git-cliff is required for release template tests. Use nix develop."
            required_in = ("ACTIVITY_LOG_REQUIRE_GIT_CLIFF", "CI", "GITHUB_ACTIONS", "IN_NIX_SHELL")
            if any(os.environ.get(key) for key in required_in):
                raise RuntimeError(message)
            raise unittest.SkipTest(message)

    def test_automatic_version_follows_tags_when_cargo_stays_on_the_development_version(self):
        config = Path(release.__file__).resolve().parents[1] / "cliff.toml"
        directory = self.enterContext(tempfile.TemporaryDirectory())
        self.enterContext(contextlib.chdir(directory))
        self.enterContext(patch.dict(os.environ, {
            "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CEILING_DIRECTORIES": str(Path.cwd().parent),
        }))
        for key in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"):
            os.environ.pop(key, None)
        shutil.copy(config, "cliff.toml")

        def git(*args):
            release.output("git", "-c", "user.name=Test", "-c", "user.email=test@example.com", *args)

        git("init", "--quiet", "-b", "main")
        git("commit", "--allow-empty", "-qm", "feat: first release")
        git("tag", "v1.0.0")
        git("commit", "--allow-empty", "-qm", "feat: add search")
        self.assertEqual(release.next_version("1.1.0", ""), "1.1.0")
        git("tag", "-a", "v1.1.0", "-m", "Release v1.1.0")
        self.assertIsNone(release.next_version("1.1.0", ""))
        with self.assertRaisesRegex(SystemExit, "override must be newer"):
            release.next_version("1.1.0", "1.1.0")
        git("commit", "--allow-empty", "-qm", "feat: add export")
        self.assertEqual(release.next_version("1.1.0", ""), "1.2.0")
        git("tag", "-a", "v1.2.0", "-m", "Release v1.2.0")
        git("commit", "--allow-empty", "-qm", "fix: handle missing titles")
        self.assertEqual(release.next_version("1.1.0", ""), "1.2.1")

    def test_rendering_with_and_without_github_data(self):
        services = ("github", "gitlab", "gitea", "bitbucket", "azure_devops")
        contributor = {"username": "octocat", "pr_number": 12, "pr_labels": [], "is_first_time": True}
        previous = {
            "version": "v1.0.0",
            "timestamp": 1735689600,
            "commits": [],
            "submodule_commits": {},
            **{service: {"contributors": []} for service in services},
        }
        commit = {
            "id": "abc1234",
            "message": "add an endpoint",
            "raw_message": "feat: add an endpoint",
            "group": "<!-- 1 -->✨ Features",
            "conventional": True,
            "merge_commit": False,
            "links": [],
            "author": {"timestamp": 0},
            "committer": {"timestamp": 0},
            **{service: {"pr_labels": [], "is_first_time": False} for service in services},
        }
        current = {**previous, "version": "v1.1.0", "previous": previous, "commits": [commit]}
        config = Path(release.__file__).resolve().parents[1] / "cliff.toml"
        args = ("--config", str(config), "--from-context", "-", "--strip", "all")
        with patch.dict(os.environ, {"GITHUB_REPO": "example/project"}):
            offline = release.cliff(*args, context=json.dumps([current, previous]))
            commit["remote"] = contributor
            current["github"] = {"contributors": [
                {**contributor, "username": "example-automation[bot]"},
                contributor,
                {**contributor, "username": "example-returner", "is_first_time": False},
            ]}
            online = release.cliff(*args, context=json.dumps([current, previous]), github_context=True)
            current["github"]["contributors"].remove(contributor)
            no_newcomers = release.cliff(
                *args, context=json.dumps([current, previous]), github_context=True,
            )
        for expected in ("by @octocat", "### New contributors", "/compare/v1.0.0...v1.1.0"):
            self.assertIn(expected, online)
        self.assertIn("[#12](https://github.com/example/project/pull/12)\n\n[Full changelog]", online)
        self.assertIn("v1.0.0...v1.1.0)\n\n## [1.0.0]", online)
        for unwanted in ("example-automation[bot]", "example-returner"):
            self.assertNotIn(unwanted, online)
        self.assertNotIn("New contributors", no_newcomers)
        for unwanted in ("by @", "New contributors", "/compare/", "/pull/"):
            self.assertNotIn(unwanted, offline)
        self.assertIn("- Add an endpoint *(abc1234)*", offline)


if __name__ == "__main__":
    unittest.main()
