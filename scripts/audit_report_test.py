"""Synthetic reports for the offline audit classifier."""

from copy import deepcopy
import json
import unittest

from audit_report import AuditResult, classify_cargo_audit, classify_pnpm


def pnpm_report():
    return {
        "actions": [],
        "advisories": {},
        "muted": [],
        "metadata": {
            "vulnerabilities": {
                "info": 0, "low": 0, "moderate": 0, "high": 0, "critical": 0,
            },
            "dependencies": 1,
            "devDependencies": 0,
            "optionalDependencies": 0,
            "totalDependencies": 1,
        },
    }


def pnpm_finding():
    return {
        "id": 123,
        "module_name": "fixture",
        "severity": "high",
        "findings": [{"version": "1.0.0", "paths": ["fixture"]}],
    }


def cargo_report():
    return {
        "database": {
            "advisory-count": 10,
            "last-commit": "a" * 40,
            "last-updated": "2026-01-01T00:00:00Z",
        },
        "lockfile": {"dependency-count": 1},
        "settings": {
            "target_arch": [],
            "target_os": [],
            "severity": None,
            "ignore": [],
            "informational_warnings": ["unmaintained", "unsound", "notice"],
        },
        "vulnerabilities": {"found": False, "count": 0, "list": []},
        "warnings": {},
    }


def cargo_finding():
    return {
        "advisory": {"id": "RUSTSEC-2099-0001"},
        "package": {"name": "fixture", "version": "1.0.0"},
        "affected": None,
        "versions": {"patched": [">=1.0.1"], "unaffected": []},
    }


def report_bytes(report):
    return json.dumps(report).encode("utf-8")


class PnpmAuditTest(unittest.TestCase):
    def test_clean_report_and_exit_agree(self):
        report = pnpm_report()
        self.assertIs(classify_pnpm(0, report_bytes(report), b""), AuditResult.CLEAN)
        self.assertIs(classify_pnpm(1, report_bytes(report), b""), AuditResult.INDETERMINATE)

    def test_advisory_report_and_exit_agree(self):
        report = pnpm_report()
        report["advisories"]["123"] = pnpm_finding()
        report["metadata"]["vulnerabilities"]["high"] = 1
        self.assertIs(classify_pnpm(1, report_bytes(report), b""), AuditResult.ADVISORY)
        self.assertIs(classify_pnpm(0, report_bytes(report), b""), AuditResult.INDETERMINATE)

    def test_filtered_or_inconsistent_severities_fail_closed(self):
        report = pnpm_report()
        counts = report["metadata"]["vulnerabilities"]
        counts["low"] = 1
        self.assertIs(classify_pnpm(0, report_bytes(report), b""), AuditResult.INDETERMINATE)
        report["advisories"]["123"] = pnpm_finding()
        self.assertIs(classify_pnpm(1, report_bytes(report), b""), AuditResult.INDETERMINATE)

    def test_typed_endpoint_transport_and_tool_errors(self):
        for code in (
            "ERR_PNPM_AUDIT_ENDPOINT_NOT_EXISTS", "ERR_PNPM_AUDIT_BAD_RESPONSE",
            "ECONNRESET", "ERR_PNPM_AUDIT_NO_LOCKFILE",
        ):
            with self.subTest(code=code):
                report = {"error": {"code": code, "message": "synthetic diagnostic"}}
                self.assertIs(classify_pnpm(1, report_bytes(report), b""), AuditResult.TOOL_FAILURE)
        mixed = pnpm_report()
        mixed["error"] = report["error"]
        self.assertIs(classify_pnpm(0, report_bytes(mixed), b""), AuditResult.INDETERMINATE)

    def test_malformed_pnpm_fields(self):
        for value in (False, -1, 0.0, "0"):
            with self.subTest(value=value):
                report = pnpm_report()
                report["metadata"]["vulnerabilities"]["critical"] = value
                self.assertIs(classify_pnpm(0, report_bytes(report), b""), AuditResult.INDETERMINATE)
        report = pnpm_report()
        report["metadata"]["vulnerabilities"].pop("moderate")
        self.assertIs(classify_pnpm(0, report_bytes(report), b""), AuditResult.INDETERMINATE)
        report = pnpm_report()
        report["advisories"]["123"] = {"severity": []}
        self.assertIs(classify_pnpm(1, report_bytes(report), b""), AuditResult.INDETERMINATE)


class CargoAuditTest(unittest.TestCase):
    def test_clean_report_and_exit_agree(self):
        report = report_bytes(cargo_report())
        self.assertIs(classify_cargo_audit(0, report, b""), AuditResult.CLEAN)
        self.assertIs(classify_cargo_audit(1, report, b""), AuditResult.INDETERMINATE)

    def test_vulnerability_count_list_and_exit_agree(self):
        report = cargo_report()
        section = report["vulnerabilities"]
        section.update(found=True, count=1, list=[cargo_finding()])
        self.assertIs(classify_cargo_audit(1, report_bytes(report), b""), AuditResult.ADVISORY)
        self.assertIs(classify_cargo_audit(0, report_bytes(report), b""), AuditResult.INDETERMINATE)
        for key, value in (("found", False), ("found", 1), ("count", 2), ("list", [{}])):
            with self.subTest(key=key, value=value):
                invalid = deepcopy(report)
                invalid["vulnerabilities"][key] = value
                self.assertIs(classify_cargo_audit(1, report_bytes(invalid), b""), AuditResult.INDETERMINATE)

    def test_warning_only_reports_with_or_without_deny(self):
        for kind in ("unmaintained", "yanked"):
            for exit_code in (0, 1):
                with self.subTest(kind=kind, exit_code=exit_code):
                    report = cargo_report()
                    warning = dict(cargo_finding(), kind=kind)
                    if kind == "yanked":
                        warning.update(advisory=None, versions=None)
                    report["warnings"][kind] = [warning]
                    self.assertIs(classify_cargo_audit(exit_code, report_bytes(report), b""), AuditResult.WARNINGS)

    def test_missing_database_and_filters_fail_closed(self):
        report = cargo_report()
        report["database"]["advisory-count"] = 0
        self.assertIs(classify_cargo_audit(0, report_bytes(report), b""), AuditResult.INDETERMINATE)
        report = cargo_report()
        report["database"]["last-updated"] = None
        self.assertIs(classify_cargo_audit(0, report_bytes(report), b""), AuditResult.INDETERMINATE)
        for key, value in (
            ("ignore", ["RUSTSEC-2099-0001"]),
            ("target_os", ["linux"]),
            ("severity", "high"),
            ("informational_warnings", []),
            ("informational_warnings", [{}]),
        ):
            with self.subTest(key=key, value=value):
                report = cargo_report()
                report["settings"][key] = value
                self.assertIs(classify_cargo_audit(0, report_bytes(report), b""), AuditResult.INDETERMINATE)

    def test_malformed_warnings_never_look_clean(self):
        for warnings in (None, {"unsound": []}, {"unsound": [{}]}, {"unknown": []}):
            with self.subTest(warnings=warnings):
                report = cargo_report()
                report["warnings"] = warnings
                self.assertIs(classify_cargo_audit(0, report_bytes(report), b""), AuditResult.INDETERMINATE)

    def test_feed_and_lockfile_failures(self):
        for exit_code, diagnostic in ((1, b"synthetic feed failure"), (2, b"synthetic lockfile failure")):
            with self.subTest(exit_code=exit_code):
                self.assertIs(classify_cargo_audit(exit_code, b"", diagnostic), AuditResult.TOOL_FAILURE)


class AuditCaptureTest(unittest.TestCase):
    def test_missing_status_abnormal_exit_and_unexpected_stderr(self):
        for classify, report in (
            (classify_cargo_audit, cargo_report()), (classify_pnpm, pnpm_report()),
        ):
            stdout = report_bytes(report)
            for exit_code in (None, -15, 127):
                with self.subTest(classify=classify.__name__, exit_code=exit_code):
                    self.assertIs(classify(exit_code, stdout, b""), AuditResult.TOOL_FAILURE)
            self.assertIs(
                classify(0, stdout, b"synthetic incomplete-audit diagnostic"),
                AuditResult.INDETERMINATE,
            )

    def test_duplicate_keys_cannot_make_a_report_look_clean(self):
        pnpm = report_bytes(pnpm_report())
        duplicate = pnpm.replace(b'"low": 0', b'"low": 1, "low": 0')
        self.assertIs(classify_pnpm(0, duplicate, b""), AuditResult.INDETERMINATE)
        cargo = report_bytes(cargo_report())
        duplicate = cargo.replace(b'"found": false', b'"found": true, "found": false')
        self.assertIs(classify_cargo_audit(0, duplicate, b""), AuditResult.INDETERMINATE)

    def test_bad_json_and_missing_reports_always_fail_closed(self):
        for classify in (classify_cargo_audit, classify_pnpm):
            for stdout in (
                b"", b"{", b"[]", b"null", b"{}", b"{}\n{}", b"\xff",
                b'{"a": 0, "a": 1}', b'{"a": NaN}', b"ignored registry failure",
            ):
                with self.subTest(classify=classify.__name__, stdout=stdout):
                    self.assertIs(classify(0, stdout, b""), AuditResult.INDETERMINATE)
            self.assertIs(classify(1, b'{"incomplete":', b""), AuditResult.INDETERMINATE)
            self.assertIs(classify(False, b"{}", b""), AuditResult.INDETERMINATE)


if __name__ == "__main__":
    unittest.main()
