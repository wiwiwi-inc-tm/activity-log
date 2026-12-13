"""Execute the workflow's actual inline scripts with synthetic data and fake subprocesses."""

import base64
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

from release_artifacts import MAIN, compact, file_map, fingerprint
from release_pipeline_test import BASE, SHA, VERSION, archive, candidate_files


def inline(step):
    first, *lines, last = step.splitlines()
    if first != "/usr/bin/python3 -I - <<'PY'" or last != "PY":
        raise ValueError("Unexpected signing shell")
    return compile("\n".join(lines), "<release.yml>", "exec")


class SignerTest(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.files = candidate_files()
        source = self.root / "source"
        source.mkdir()
        for name, data in self.files.items():
            (source / name).write_bytes(data)
        self.approved = dict(ref=MAIN, base=BASE, sha=SHA, version=VERSION, run="42", attempt="1",
                             dry_run="true")
        self.staged = dict(role="stage", id="8", run="42", sha=SHA, attempt="2",
                           input=fingerprint(self.approved), files=file_map(source),
                           digest=archive(self.root, "stage", self.files))
        self.output = self.root / "output"
        self.enterContext(patch.dict(os.environ, {
            "RUNNER_TEMP": str(self.root), "GITHUB_OUTPUT": str(self.output),
            "GITHUB_RUN_ID": "42", "GITHUB_RUN_ATTEMPT": "3", "GITHUB_SHA": BASE,
            "GITHUB_REF": MAIN, "MODE": "main", "APPROVED": compact(self.approved),
            "STAGED": compact(self.staged), "TAURI_SIGNING_PRIVATE_KEY": "sentinel",
            "TAURI_SIGNING_PRIVATE_KEY_PASSWORD": "fake-password",
            "NODE_OPTIONS": "untrusted", "NODE_PATH": "untrusted", "NAPI_RS_FORCE_WASI": "true",
        }, clear=True))
        self.calls = []
        self.enterContext(patch("subprocess.run", side_effect=self.fake_node))
        self.enterContext(patch("http.client.HTTPSConnection", side_effect=AssertionError("network")))

    def fake_node(self, command, *, env, cwd, stdin, stdout, stderr, check, timeout):
        self.assertEqual(command[:4], ["/fake/node", "--no-global-search-paths", cwd / "tauri.js", "signer"])
        self.assertIs(stdin, subprocess.DEVNULL)
        self.assertIs(stdout, subprocess.DEVNULL)
        self.assertIs(stderr, subprocess.DEVNULL)
        self.assertTrue(check)
        self.assertEqual(env["NAPI_RS_NATIVE_LIBRARY_PATH"], str(cwd / "cli.linux-x64-gnu.node"))
        self.assertEqual(env["PATH"], "/nonexistent")
        self.assertFalse({"NODE_OPTIONS", "NODE_PATH", "NAPI_RS_FORCE_WASI", "GITHUB_OUTPUT"} & env.keys())
        if command[4] == "generate":
            self.assertNotIn("TAURI_SIGNING_PRIVATE_KEY", env)
            self.key = command[-1]
            self.key.write_text("synthetic disposable key")
            self.key.with_suffix(".pub").write_text("disposable")
            return
        self.assertEqual(command[4:7], ["sign", "--app-version", VERSION])
        if os.environ["MODE"] == "main":
            self.assertEqual(env["TAURI_SIGNING_PRIVATE_KEY"], "sentinel")
            self.assertEqual(env["TAURI_SIGNING_PRIVATE_KEY_PASSWORD"], "fake-password")
        else:
            self.assertNotIn("TAURI_SIGNING_PRIVATE_KEY", env)
            self.assertEqual(env["TAURI_SIGNING_PRIVATE_KEY_PATH"], str(self.key))
        path = command[-1]
        self.assertEqual(path.read_bytes(), self.files[path.name])
        self.calls.append(path.name)
        Path(str(path) + ".sig").write_bytes(base64.b64encode(path.name.encode()))

    def sign(self):
        tools = self.root / "tauri-signer"
        tools.mkdir()
        (tools / "node-path").write_text("/fake/node")
        for name in ("tauri.js", "main.js", "index.js", "cli.linux-x64-gnu.node"):
            (tools / name).touch()
        exec(inspect_step, {})
        exec(sign_step, {})
        text = self.output.read_text()
        self.assertNotIn("sentinel", text)
        result = json.loads(text.removeprefix("signed="))
        self.assertEqual(result["stage"], fingerprint(self.staged))
        self.assertCountEqual(self.calls, [name for name in self.files if not name.endswith(".dmg")])
        self.assertEqual(set(result["signatures"]), set(self.calls))
        return result

    def test_bootstrap_refuses_unverified_archives_and_members(self):
        scope = {}
        node = Path("/fake/node")
        buf = io.BytesIO()
        data = b"fixture"
        with tarfile.open(fileobj=buf, mode="w:gz") as archive:
            member = tarfile.TarInfo("package/tauri.js")
            member.size = len(data)
            archive.addfile(member, io.BytesIO(data))
        tar = buf.getvalue()
        integrity = base64.b64encode(hashlib.sha512(tar).digest()).decode()
        members = {"tauri.js": hashlib.sha256(data).hexdigest()}

        def response():
            stream = io.BytesIO(tar)
            stream.status = 200
            return stream

        with (
            patch.object(Path, "glob", return_value=[node]),
            patch("subprocess.check_output", return_value=b"v24.0.0") as version,
            patch("http.client.HTTPSConnection") as https,
        ):
            https.return_value.getresponse.side_effect = response
            with self.assertRaisesRegex(SystemExit, "distribution"):
                exec(bootstrap, scope)
            version.assert_called_once_with([node, "--version"], env={})
            https.assert_called_once_with("registry.npmjs.org", timeout=30)
            https.return_value.request.assert_called_once_with("GET", "/@tauri-apps/cli/-/cli-2.13.0.tgz")
            fetch = scope["fetch"]
            with self.assertRaisesRegex(SystemExit, "distribution"):
                fetch("cli", len(tar), "AAAA", members)
            with self.assertRaisesRegex(SystemExit, "member"):
                fetch("cli", len(tar), integrity, {"tauri.js": "0" * 64})
            fetch("cli", len(tar), integrity, members)
            self.assertEqual((self.root / "tauri-signer/tauri.js").read_bytes(), data)

    def test_main_dry_run_uses_only_protected_signer(self):
        self.assertNotIn("public", self.sign())

    def disposable(self):
        self.approved["ref"] = "refs/heads/feature"
        self.staged["input"] = fingerprint(self.approved)
        os.environ.update(MODE="disposable", GITHUB_REF=self.approved["ref"],
                          APPROVED=compact(self.approved), STAGED=compact(self.staged))

    def test_disposable_key_is_removed(self):
        self.disposable()
        self.assertEqual(self.sign()["public"], "disposable")
        self.assertFalse(self.key.parent.exists())

    def test_failed_signing_drops_the_key_and_emits_nothing(self):
        self.disposable()

        def fail(command, **kwargs):
            if command[4] == "sign":
                raise subprocess.CalledProcessError(1, ["fake"])
            self.fake_node(command, **kwargs)

        with patch("subprocess.run", side_effect=fail), self.assertRaises(subprocess.CalledProcessError):
            self.sign()
        self.assertFalse(self.key.parent.exists())
        self.assertFalse(self.output.exists())

    def test_no_signing_without_both_secret_values(self):
        del os.environ["TAURI_SIGNING_PRIVATE_KEY_PASSWORD"]
        with self.assertRaises(SystemExit):
            self.sign()
        self.assertFalse(self.calls)

    def test_stage_substitution_is_rejected_before_signing(self):
        self.files[next(iter(self.files))] = b"changed"
        archive(self.root, "stage", self.files)
        with self.assertRaises(SystemExit):
            self.sign()
        self.assertFalse(self.calls)

    def test_repackaged_dmg_is_rejected_before_signing(self):
        dmg, = (name for name in self.files if name.endswith(".dmg"))
        self.files[dmg] = b"substituted"
        self.staged["digest"] = archive(self.root, "stage", self.files)
        os.environ["STAGED"] = compact(self.staged)
        with self.assertRaises(SystemExit):
            self.sign()
        self.assertFalse(self.calls)

    def test_wrong_parent_fails_before_signing(self):
        os.environ["APPROVED"] = compact(self.approved | {"id": "substituted"})
        with self.assertRaises(SystemExit):
            self.sign()
        self.assertFalse(self.calls)


if __name__ == "__main__":
    bootstrap, inspect_step, sign_step = map(inline, json.load(sys.stdin))
    unittest.main()
