import contextlib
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
            patch("release.cliff", side_effect=[json.dumps(releases), section, ""]) as cliff,
            patch("release.write_version"),
        ):
            self.command("prepare", "--notes", "notes.md", "--changelog", "section.md")
        return releases, cliff

    def test_prepare_renders_all_outputs_from_one_context(self):
        releases, cliff = self.prepare("new notes")
        fetch, notes, changelog = cliff.call_args_list
        self.assertEqual(fetch.args, ("--tag", "v1.1.0", "--context"))
        self.assertEqual(fetch.kwargs["github_token"], "test-token")
        self.assertEqual(notes.args, ("--from-context", "-", "--strip", "all"))
        self.assertEqual(changelog.args, ("--from-context", "-", "--output", "CHANGELOG.md"))
        self.assertEqual(json.loads(notes.kwargs["context"]), releases[:1])
        self.assertEqual(json.loads(changelog.kwargs["context"]), releases)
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
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.bundles = root / "desktop-builds"
        self.bundles.mkdir()
        self.staged = root / "stage"
        for name in (
            "Activity Log_1.2.3_x64-setup.exe", "Activity Log_1.2.3_aarch64.dmg",
            "Activity Log_1.2.3_amd64.AppImage", "Activity Log_1.2.3_amd64.deb",
            "Activity Log-1.2.3-1.x86_64.rpm",
        ):
            (self.bundles / name).touch()

    def app_archive(self, *, version="1.2.3", identifier="com.activitylog.desktop", cpu=0x0100000C):
        plist = plistlib.dumps({
            "CFBundleShortVersionString": version,
            "CFBundleIdentifier": identifier,
            "CFBundleExecutable": "activity-log",
        })
        with tarfile.open(self.bundles / "Activity Log.app.tar.gz", "w:gz") as archive:
            for path, data in (("Info.plist", plist), ("MacOS/activity-log", struct.pack("<II", 0xFEEDFACF, cpu))):
                member = tarfile.TarInfo(f"Activity Log.app/Contents/{path}")
                member.size = len(data)
                archive.addfile(member, io.BytesIO(data))

    def test_bad_app_bundle_is_refused_before_any_assets_move(self):
        for field, reason in (
            ({"version": "1.2.2"}, "CFBundleShortVersionString"),
            ({"identifier": "org.example.app"}, "CFBundleIdentifier"),
            ({"cpu": 0x01000007}, "thin arm64 Mach-O"),
        ):
            with self.subTest(field=field), self.assertRaisesRegex(SystemExit, reason):
                self.app_archive(**field)
                release_assets.stage(self.bundles, self.staged, "1.2.3")
            self.assertFalse(self.staged.exists())
            self.assertEqual(len(list(self.bundles.iterdir())), 6)

    def test_other_bundles_still_require_the_tag_version_in_the_filename(self):
        self.app_archive()
        bundle = self.bundles / "Activity Log-1.2.3-1.x86_64.rpm"
        bundle.rename(bundle.with_name("Activity Log-1.2.2-1.x86_64.rpm"))
        with self.assertRaisesRegex(SystemExit, "expected filename version 1.2.3"):
            release_assets.stage(self.bundles, self.staged, "1.2.3")
        self.assertFalse(self.staged.exists())

    def staged_and_signed(self):
        self.app_archive()
        release_assets.stage(self.bundles, self.staged, "1.2.3")
        self.assertEqual(
            {path.name for path in self.staged.iterdir()},
            {*self.FILES.values(), "Activity-Log_1.2.3_aarch64.dmg"},
        )
        for name in self.FILES.values():
            (self.staged / f"{name}.sig").write_text(f"signature of {name}\n", encoding="utf-8")

    def manifest(self, notes):
        path = self.staged.parent / "section.md"
        path.write_text(notes, encoding="utf-8")
        release_assets.manifest(self.staged, "1.2.3", "example/project", path)
        return json.loads((self.staged / "latest.json").read_text(encoding="utf-8"))

    def test_manifest_has_the_default_platform_keys_and_the_notes(self):
        self.staged_and_signed()
        self.assertEqual(self.manifest("### Features\n\n- Add an endpoint\n"), {
            "version": "1.2.3",
            "notes": "### Features\n\n- Add an endpoint",
            # Only `{os}-{arch}-{installer}`: an `{os}-{arch}` key would reach every bundle.
            "platforms": {
                target: {"url": self.PREFIX + name, "signature": f"signature of {name}"}
                for target, name in self.FILES.items()
            },
        })

    def test_manifest_leaves_out_blank_notes(self):
        self.staged_and_signed()
        for notes in ("", "\n", "  \n\t\n"):
            with self.subTest(notes=notes):
                self.assertNotIn("notes", self.manifest(notes))

    def test_manifest_refuses_a_missing_or_empty_signature(self):
        self.staged_and_signed()
        signature = self.staged / f"{self.FILES['linux-x86_64-deb']}.sig"
        signature.write_text("\n", encoding="utf-8")
        with self.assertRaisesRegex(SystemExit, "Missing signature"):
            self.manifest("")
        signature.unlink()
        with self.assertRaises(FileNotFoundError):
            self.manifest("")
        self.assertFalse((self.staged / "latest.json").exists())

    def assemble(self, env, disposable_key=None):
        """Assemble with a fake signer and checker; give the calls and the checker's view."""
        self.app_archive()
        release_assets.stage(self.bundles, self.staged, "1.2.3")
        config = self.staged.parent / "tauri.conf.json"
        config.write_text(json.dumps({"plugins": {"updater": {"pubkey": "config key"}}}), encoding="utf-8")
        notes = self.staged.parent / "section.md"
        notes.write_text("- Add an endpoint\n", encoding="utf-8")
        signed, checked = [], []

        def run(command, *, env=None, **_):
            if command[0] == "check-update-files":
                checked.append((command, dict(os.environ)))
                return
            signed.append((Path(command[-1]).name, env))
            Path(command[-1] + ".sig").write_text("signature", encoding="utf-8")

        with (
            patch.dict(os.environ, env, clear=True),
            patch.object(release_assets, "TAURI_CONFIG", config),
            patch("release_assets.subprocess.run", side_effect=run),
        ):
            release_assets.assemble(
                self.staged, "1.2.3", "example/project", notes, Path("check-update-files"),
                disposable_key,
            )
        return signed, checked

    def test_assemble_signs_each_update_file_once_and_checks_against_the_config_key(self):
        signed, checked = self.assemble({
            release_assets.PRIVATE_KEY: "private key", release_assets.PASSWORD: "password",
        })
        self.assertEqual(sorted(name for name, _ in signed), sorted(self.FILES.values()))
        for _, env in signed:
            self.assertEqual(env[release_assets.PRIVATE_KEY], "private key")
            self.assertEqual(env[release_assets.PASSWORD], "password")
        (command, checker_env), = checked
        self.assertEqual(command[command.index("--pubkey") + 1], "config key")
        self.assertEqual(command.count("--pubkey"), 1)
        self.assertNotIn(release_assets.PRIVATE_KEY, checker_env)
        self.assertNotIn(release_assets.PASSWORD, checker_env)
        latest = json.loads((self.staged / "latest.json").read_text(encoding="utf-8"))
        self.assertEqual(set(latest["platforms"]), set(self.FILES))
        self.assertEqual(latest["notes"], "- Add an endpoint")

    def test_assemble_with_a_disposable_key_checks_against_its_public_key(self):
        key = self.staged.parent / "k"
        key.with_suffix(".pub").write_text("disposable key\n", encoding="utf-8")
        signed, checked = self.assemble({}, disposable_key=key)
        self.assertEqual(len(signed), len(self.FILES))
        for _, env in signed:
            self.assertEqual(env[release_assets.PRIVATE_KEY + "_PATH"], str(key))
            self.assertNotIn(release_assets.PRIVATE_KEY, env)
        (command, _), = checked
        self.assertEqual(command[command.index("--pubkey") + 1], "disposable key")

    def test_assemble_refuses_to_sign_without_the_release_key(self):
        with self.assertRaisesRegex(SystemExit, "missing its updater signing key"):
            self.assemble({})
        self.assertFalse((self.staged / "latest.json").exists())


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
