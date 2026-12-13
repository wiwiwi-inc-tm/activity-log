"""Classify captured audit output for offline fixture tests.

Formats checked against pnpm 10.33.0/10.34.7's bundled audit command and
RustSec's cargo-audit v0.22.0 (rustsec/src/report.rs, cargo-audit/src/auditor.rs
and cargo-audit/src/commands/audit.rs). Capture stdout and stderr separately.

Results describe the available evidence. They cannot establish feed freshness,
invocation flags, or completeness when a tool suppresses diagnostics such as
Cargo Audit's optional yank-index update failure.
"""

from __future__ import annotations

from collections.abc import Callable
from enum import Enum
import json


class AuditResult(Enum):
    CLEAN = "clean"
    ADVISORY = "advisory"
    WARNINGS = "warnings"
    TOOL_FAILURE = "tool_failure"
    INDETERMINATE = "indeterminate"


_PNPM_LEVELS = {"low", "moderate", "high", "critical"}
_CARGO_INFORMATIONAL = {"notice", "unmaintained", "unsound"}


def classify_pnpm(exit_code: int | None, stdout: bytes, stderr: bytes) -> AuditResult:
    return _classify(exit_code, stdout, stderr, _pnpm_report)


def classify_cargo_audit(exit_code: int | None, stdout: bytes, stderr: bytes) -> AuditResult:
    return _classify(exit_code, stdout, stderr, _cargo_report)


def _classify(
    exit_code: int | None,
    stdout: bytes,
    stderr: bytes,
    report_result: Callable[[dict, int], AuditResult],
) -> AuditResult:
    if exit_code is None:
        return AuditResult.TOOL_FAILURE
    if type(exit_code) is not int:
        return AuditResult.INDETERMINATE
    if exit_code not in (0, 1) or (exit_code == 1 and not stdout.strip()):
        return AuditResult.TOOL_FAILURE

    try:
        report = _object(json.loads(
            stdout.decode("utf-8"),
            object_pairs_hook=_unique_object,
            parse_constant=_reject_constant,
        ))
        result = report_result(report, exit_code)
    except (ValueError, KeyError, RecursionError):
        return AuditResult.INDETERMINATE

    if stderr.strip() and result is not AuditResult.TOOL_FAILURE:
        return AuditResult.INDETERMINATE
    return result


def _unique_object(pairs: list) -> dict:
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate JSON key")
    return obj


def _reject_constant(_value: str) -> None:
    raise ValueError("non-JSON constant")


def _object(value: object) -> dict:
    if not isinstance(value, dict):
        raise ValueError("expected an object")
    return value


def _count(value: object) -> int:
    if type(value) is not int or value < 0:
        raise ValueError("expected a nonnegative count")
    return value


def _text(value: object) -> bool:
    return isinstance(value, str) and bool(value.strip())


def _pnpm_report(report: dict, exit_code: int) -> AuditResult:
    if "error" in report:
        error = _object(report["error"])
        if {"advisories", "metadata"} & report.keys() or not _text(error["code"]):
            return AuditResult.INDETERMINATE
        return AuditResult.TOOL_FAILURE

    advisories = _object(report["advisories"])
    counts = _object(_object(report["metadata"])["vulnerabilities"])
    if not _PNPM_LEVELS <= counts.keys() <= _PNPM_LEVELS | {"info"}:
        return AuditResult.INDETERMINATE

    # pnpm filters the advisory map, leaving the registry severity counts intact.
    # Require evidence for each reported severity in both places.
    counted_levels = {level for level, count in counts.items() if _count(count)}
    advisory_levels = set()
    for key, advisory in advisories.items():
        row = _object(advisory)
        level = row["severity"]
        if not isinstance(level, str) or level not in _PNPM_LEVELS:
            return AuditResult.INDETERMINATE
        if not _text(key) or not _text(row["module_name"]):
            return AuditResult.INDETERMINATE
        advisory_levels.add(level)

    expected_exit = 1 if advisories else 0
    if counted_levels != advisory_levels or exit_code != expected_exit:
        return AuditResult.INDETERMINATE
    return AuditResult.ADVISORY if advisories else AuditResult.CLEAN


def _cargo_report(report: dict, exit_code: int) -> AuditResult:
    if "error" in report:
        return AuditResult.INDETERMINATE

    database = _object(report["database"])
    if not _count(database["advisory-count"]):
        return AuditResult.INDETERMINATE
    commit, updated = database["last-commit"], database["last-updated"]
    if not ((commit is None and updated is None) or (_text(commit) and _text(updated))):
        return AuditResult.INDETERMINATE
    dependency_count = _count(_object(report["lockfile"])["dependency-count"])

    settings = _object(report["settings"])
    informational = settings["informational_warnings"]
    if (
        settings["ignore"] != []
        or settings["target_arch"] != []
        or settings["target_os"] != []
        or settings["severity"] is not None
        or not isinstance(informational, list)
        or not all(isinstance(kind, str) for kind in informational)
        or not _CARGO_INFORMATIONAL.issubset(informational)
    ):
        return AuditResult.INDETERMINATE

    vulnerabilities = _object(report["vulnerabilities"])
    rows = vulnerabilities["list"]
    if (
        not isinstance(rows, list)
        or _count(vulnerabilities["count"]) != len(rows)
        or vulnerabilities["found"] is not bool(rows)
        or not all(_cargo_finding(row) for row in rows)
    ):
        return AuditResult.INDETERMINATE

    warnings = _object(report["warnings"])
    for kind, group in warnings.items():
        if (
            kind not in _CARGO_INFORMATIONAL | {"yanked"}
            or not isinstance(group, list)
            or not group
            or not all(_cargo_finding(row, kind) for row in group)
        ):
            return AuditResult.INDETERMINATE

    if not dependency_count and (rows or warnings):
        return AuditResult.INDETERMINATE
    if rows:
        return AuditResult.ADVISORY if exit_code == 1 else AuditResult.INDETERMINATE
    if warnings:
        # --deny can change the exit status for the same warning report.
        return AuditResult.WARNINGS
    return AuditResult.CLEAN if exit_code == 0 else AuditResult.INDETERMINATE


def _cargo_finding(value: object, warning_kind: str | None = None) -> bool:
    row = _object(value)
    package = _object(row["package"])
    if not (_text(package["name"]) and _text(package["version"])):
        return False
    if warning_kind is not None and row["kind"] != warning_kind:
        return False
    if warning_kind == "yanked":
        return row["advisory"] is None
    return _text(_object(row["advisory"])["id"])
