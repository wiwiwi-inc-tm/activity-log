import base64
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


def tauri_record(algorithm, kid, body_size, comment):
    record = algorithm + int(kid, 16).to_bytes(8, "little") + bytes(body_size)
    lines = b"untrusted comment: " + comment + b"\n" + base64.b64encode(record) + b"\n"
    return base64.b64encode(lines).decode("ascii")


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
            self.command("prepare", "--notes", "notes.md")
        cliff.assert_not_called()

    def test_context_fetch_failure_leaves_release_files_untouched(self):
        paths = (Path("notes.md"), release.CHANGELOG, release.MANIFEST)
        for path in paths:
            path.write_text(path.name, encoding="utf-8")
        with (
            patch.dict(os.environ, GITHUB_ENV),
            patch("release.cliff", side_effect=SystemExit("git-cliff failed with GitHub metadata")),
            self.assertRaisesRegex(SystemExit, "git-cliff failed with GitHub metadata"),
        ):
            self.command("prepare", "--notes", "notes.md")
        for path in paths:
            self.assertEqual(path.read_text(encoding="utf-8"), path.name)

    def test_prepare_renders_both_outputs_from_one_context(self):
        releases = [
            {"version": "v1.1.0", "commits": [{"remote": {"username": "octocat"}}]},
            {"version": "v1.0.0", "commits": []},
        ]
        with (
            patch.dict(os.environ, GITHUB_ENV),
            patch("release.cliff", side_effect=[json.dumps(releases), "new notes", ""]) as cliff,
            patch("release.write_version"),
        ):
            self.command("prepare", "--notes", "notes.md")
        fetch, notes, changelog = cliff.call_args_list
        self.assertEqual(fetch.args, ("--tag", "v1.1.0", "--context"))
        self.assertEqual(fetch.kwargs["github_token"], "test-token")
        self.assertEqual(notes.args, ("--from-context", "-", "--strip", "all"))
        self.assertEqual(changelog.args, ("--from-context", "-", "--output", "CHANGELOG.md"))
        self.assertEqual(json.loads(notes.kwargs["context"]), releases[:1])
        self.assertEqual(json.loads(changelog.kwargs["context"]), releases)
        self.assertTrue(Path("notes.md").read_text(encoding="utf-8").endswith("\n\nnew notes\n"))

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
    CURRENT = "0123456789ABCDEF"
    HISTORICAL = "FEDCBA9876543210"
    UNPUBLISHED = "1234567890ABCDEF"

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

    def test_manifest_has_only_keyed_platforms_with_staged_names(self):
        self.app_archive()
        release_assets.stage(self.bundles, self.staged, "1.2.3")
        files = {
            "windows-x86_64-nsis": "Activity-Log_1.2.3_x64-setup.exe",
            "darwin-aarch64-app": "Activity-Log_1.2.3_aarch64.app.tar.gz",
            "linux-x86_64-appimage": "Activity-Log_1.2.3_amd64.AppImage",
            "linux-x86_64-deb": "Activity-Log_1.2.3_amd64.deb",
            "linux-x86_64-rpm": "Activity-Log-1.2.3-1.x86_64.rpm",
        }
        self.assertEqual(
            {path.name for path in self.staged.iterdir()},
            {*files.values(), "Activity-Log_1.2.3_aarch64.dmg"},
        )
        ids = ("5034724B30B096B7", "0123456789ABCDEF")
        repository = "example/project"
        prefix = f"https://github.com/{repository}/releases/download/v1.2.3/"
        for name in files.values():
            (self.staged / f"{name}.sig").write_text("unkeyed", encoding="utf-8")
        with self.assertRaises(FileNotFoundError):
            release_assets.manifest(self.staged, "1.2.3", repository, ids)
        for name in files.values():
            for kid in ids:
                (self.staged / f"{name}.{kid}.sig").write_text(f"signature-{kid}\n", encoding="utf-8")
        release_assets.manifest(self.staged, "1.2.3", repository, ids)
        self.assertEqual(json.loads((self.staged / "latest.json").read_text(encoding="utf-8")), {
            "version": "1.2.3",
            "platforms": {
                f"{target}-{kid}": {"url": prefix + name, "signature": f"signature-{kid}"}
                for target, name in files.items() for kid in ids
            },
        })


    def assemble_with_keys(self, current, *, previous=None, published=()):
        self.app_archive()
        release_assets.stage(self.bundles, self.staged, "1.2.3")
        keys = {
            kid: tauri_record(b"Ed", kid, 32, b"test public key")
            for kid in (self.CURRENT, *published)
        }
        config = self.staged.parent / "tauri.conf.json"
        updater = {"pubkey": keys[self.CURRENT]}
        config.write_text(json.dumps({"plugins": {"updater": updater}}), encoding="utf-8")
        # The fake private keys stand in for opaque signer inputs. Only the test
        # signer understands them and writes a Tauri-wrapped signature record.
        env = {release_assets.PRIVATE_KEY: current}
        if previous is not None:
            env[release_assets.PRIVATE_KEY + "_PREVIOUS"] = previous

        def run(command, *, env=None, **_):
            if command[0] == "check-update-files":
                return
            kid = env[release_assets.PRIVATE_KEY]
            sidecar = Path(command[-1] + ".sig")
            sidecar.write_text(tauri_record(b"ED", kid, 64, b"test signature"), encoding="utf-8")

        with (
            patch.dict(os.environ, env, clear=True),
            patch.object(release_assets, "TAURI_CONFIG", config),
            patch.object(release_assets, "published_keys", return_value=keys),
            patch("release_assets.subprocess.run", side_effect=run),
        ):
            release_assets.assemble(self.staged, "1.2.3", "example/project", Path("check-update-files"), None)

    def test_refuses_a_current_signing_key_that_differs_from_the_config(self):
        with self.assertRaisesRegex(SystemExit, f"unexpected key ID {self.HISTORICAL}"):
            self.assemble_with_keys(self.HISTORICAL, published=(self.HISTORICAL,))
        self.assertFalse((self.staged / "latest.json").exists())

    def test_refuses_a_previous_signing_key_without_a_published_release(self):
        with self.assertRaisesRegex(SystemExit, f"unexpected key ID {self.UNPUBLISHED}"):
            self.assemble_with_keys(self.CURRENT, previous=self.UNPUBLISHED, published=(self.HISTORICAL,))
        self.assertFalse((self.staged / "latest.json").exists())

    def test_refuses_to_assemble_without_the_published_keys_signature(self):
        with self.assertRaises(FileNotFoundError) as error:
            self.assemble_with_keys(self.CURRENT, published=(self.HISTORICAL,))
        missing = Path(error.exception.filename)
        self.assertEqual(missing.parent, self.staged)
        self.assertTrue(missing.name.endswith(f".{self.HISTORICAL}.sig"), missing.name)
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

    def pubkey(self, kid):
        # The comment is untrusted. Only the ID in the key bytes is pinned.
        return tauri_record(b"Ed", kid, 32, b"key 5034724B30B096B7")

    def test_check_pins_the_key_bytes_and_requires_signed_versions(self):
        updater = {"pubkey": self.pubkey("5034724B30B096B7"), "requireSignedVersion": True}
        config = {"plugins": {"updater": updater}}
        self.write(self.config, config)
        release.check_updater_config()
        updater["pubkey"] = self.pubkey("0123456789ABCDEF")
        self.write(self.config, config)
        with self.assertRaisesRegex(SystemExit, "must embed updater key 5034724B30B096B7"):
            release.check_updater_config()
        updater["pubkey"] = "malformed"
        self.write(self.config, config)
        with self.assertRaisesRegex(SystemExit, "Invalid Tauri updater public key"):
            release.check_updater_config()
        updater.update(pubkey=self.pubkey("5034724B30B096B7"), requireSignedVersion=False)
        self.write(self.config, config)
        with self.assertRaisesRegex(SystemExit, "must require a signed updater version"):
            release.check_updater_config()

    def test_only_the_release_overlay_can_create_updater_artifacts(self):
        self.write(self.config, {"plugins": {"updater": {
            "pubkey": self.pubkey("5034724B30B096B7"), "requireSignedVersion": True,
        }}})
        self.write(self.config.with_name("tauri.windows.conf.json"), {
            "bundle": {"createUpdaterArtifacts": False},
        })
        with self.assertRaisesRegex(SystemExit, "Only .*tauri.release.conf.json can set createUpdaterArtifacts"):
            release.check_updater_config()


    def test_trusts_current_and_supported_published_keys(self):
        current = self.pubkey("5034724B30B096B7")
        previous = self.pubkey("0123456789ABCDEF")
        releases = [[
            {"tag_name": "v1.0.0", "draft": False, "published_at": "2026-01-01"},
            {"tag_name": "v1.1.0", "draft": False, "published_at": "2026-02-01"},
        ], [
            {"tag_name": "v1.2.0", "draft": False, "published_at": "2026-03-01"},
            {"tag_name": "v1.3.0", "draft": True, "published_at": None},
        ]]
        results = [
            json.dumps(releases), "before-updater\n", b"tauri.conf.json", "{}",
            "previous-key\n", b"tauri.conf.json", json.dumps({"plugins": {"updater": {"pubkey": previous}}}),
        ]
        with (
            patch("release_assets.UNSUPPORTED_RELEASES", {"v1.2.0"}),
            patch("release_assets.subprocess.check_output", side_effect=results) as run,
        ):
            keys = release_assets.published_keys("example/project", current)
        self.assertEqual(keys, {"5034724B30B096B7": current, "0123456789ABCDEF": previous})
        tag_lookups = [call.args[0][-1] for call in run.call_args_list if call.args[0][:2] == ["git", "rev-parse"]]
        self.assertEqual(tag_lookups, ["refs/tags/v1.0.0^{commit}", "refs/tags/v1.1.0^{commit}"])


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
