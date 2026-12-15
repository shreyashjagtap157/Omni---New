#!/usr/bin/env python3
"""Fail-closed validator for Omni's fixed 26-item first-stage inventory.

The Markdown remains structurally checked, while ci/inventory.json is the authority
for requirement IDs, statuses, totals, and evidence bindings.  This validator does
not grant formal approval, production Authenticode trust, or release qualification.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path
from typing import Any

EXPECTED_GATE_IDS = {
    *(f"COMP-{number:03d}" for number in range(1, 17)),
    *(f"COMP-{number:03d}" for number in range(19, 25)),
    "INST-002",
    "INST-003",
    "PLAT-001",
    "ADR-0002",
}
EXCLUDED_IDS = {"COMP-017", "COMP-018"}
EXPECTED_TOTAL = 26
VALID_STATUSES = {
    "Verified",
    "Partial",
    "Accepted",
    "Blocked",
    "Approved-for-Deferral",
}
VALID_SCOPE_CLASSES = {
    "Required-for-release",
    "Required-for-architecture",
    "Optional",
    "Out-of-scope",
}
SHA_RE = re.compile(r"^[0-9a-f]{40}$")
RUN_RE = re.compile(r"^[1-9][0-9]*$")
EXCLUSION_STATUS = {
    "COMP-017": "N/A (duplicate of COMP-011; not a separate mandatory requirement)",
    "COMP-018": "N/A (identifier does not exist)",
}
COMMIT_CACHE: dict[tuple[str, str], str] = {}
CI_RUN_CACHE: dict[tuple[str, str], tuple[str, str | None]] = {}


def _table_cells(line: str) -> list[str]:
    return [cell.strip() for cell in line.strip().strip("|").split("|")]


def _section(content: str, heading_prefix: str) -> list[str]:
    lines = content.splitlines()
    start = next((i for i, line in enumerate(lines) if line.strip().startswith(heading_prefix)), None)
    if start is None:
        return []
    end = next((i for i in range(start + 1, len(lines)) if lines[i].startswith("## ")), len(lines))
    return lines[start + 1 : end]


def _identifier(value: str) -> bool:
    return bool(re.fullmatch(r"(?:COMP|INST|PLAT)-\d{3}|ADR-\d{4}", value))


def parse_status_records(content: str) -> tuple[dict[str, str], list[str]]:
    lines = _section(content, "## Requirement Identifier Status Summary")
    records: dict[str, str] = {}
    errors: list[str] = []
    if not lines:
        return records, ["Missing 'Requirement Identifier Status Summary' section."]

    for line in lines:
        if not line.lstrip().startswith("|"):
            continue
        cells = _table_cells(line)
        if len(cells) < 2 or not _identifier(cells[0]):
            continue
        if cells[0] in records:
            errors.append(f"Status table contains duplicate ID {cells[0]}.")
        else:
            records[cells[0]] = cells[1]

    if not records:
        errors.append("Status table contains no requirement records.")
    return records, errors


def parse_summary(content: str) -> tuple[dict[str, int], str, list[str]]:
    lines = _section(content, "## Summary")
    counts: dict[str, int] = {}
    verified_listing = ""
    errors: list[str] = []
    for line in lines:
        if not line.lstrip().startswith("|"):
            continue
        cells = _table_cells(line)
        if len(cells) < 2:
            continue
        label = cells[0].replace("*", "").strip()
        value = cells[1].replace("*", "").strip()
        if label in {"Verified", "Partial", "Accepted", "Blocked", "Approved-for-Deferral", "Total"}:
            try:
                counts[label] = int(value)
            except ValueError:
                errors.append(f"Summary count for {label} is invalid: {value!r}.")
        if label == "Verified" and len(cells) >= 3:
            verified_listing = cells[2]

    for name in ("Verified", "Partial", "Accepted", "Blocked", "Total"):
        if name not in counts:
            errors.append(f"Summary is missing the {name} count.")
    if not verified_listing:
        errors.append("Summary is missing the Verified identifier listing.")
    return counts, verified_listing, errors


def expand_identifier_listing(listing: str) -> tuple[set[str], list[str]]:
    expanded: set[str] = set()
    errors: list[str] = []
    for raw in listing.split(","):
        token = raw.strip()
        range_match = re.fullmatch(r"([A-Z]+)-(\d{3})[–-](\d{3})", token)
        single_match = re.fullmatch(r"([A-Z]+)-(\d{3,4})", token)
        if range_match:
            prefix, first, last = range_match.groups()
            start, stop = int(first), int(last)
            if stop < start:
                errors.append(f"Reversed range in Verified listing: {token!r}.")
                continue
            expanded.update(f"{prefix}-{number:03d}" for number in range(start, stop + 1))
        elif single_match:
            prefix, digits = single_match.groups()
            expanded.add(f"{prefix}-{int(digits):0{len(digits)}d}")
        else:
            errors.append(f"Unparseable Verified listing token: {token!r}.")
    return expanded, errors


def parse_detail_ids(content: str, heading_prefix: str) -> tuple[list[str], list[str]]:
    lines = _section(content, heading_prefix)
    ids: list[str] = []
    if not lines:
        return ids, [f"Missing detail section {heading_prefix!r}."]
    for line in lines:
        if not line.lstrip().startswith("|"):
            continue
        cells = _table_cells(line)
        if cells and _identifier(cells[0]):
            ids.append(cells[0])
    duplicates = sorted(item for item, count in Counter(ids).items() if count > 1)
    errors = [f"{heading_prefix} contains duplicate IDs: {duplicates}."] if duplicates else []
    return ids, errors


def source_evidence_errors(repository_root: Path) -> list[str]:
    errors: list[str] = []
    placeholders = {
        "compiler/omni-pkg/src/main.rs": ("TODO: Implement", "omni-pkg package manager"),
        "compiler/omni-build/src/main.rs": ("TODO: Implement", "omni-build build tool"),
    }
    for relative, markers in placeholders.items():
        path = repository_root / relative
        if not path.is_file():
            errors.append(f"COMP-019 source evidence is missing: {relative}.")
            continue
        source = path.read_text(encoding="utf-8")
        found = [marker for marker in markers if marker in source]
        if found:
            errors.append(
                f"COMP-019 source evidence is not substantiated: {relative} contains "
                f"placeholder marker(s) {found!r}."
            )
    return errors


def _run_git(repository_root: Path, arguments: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["git", "-C", str(repository_root), *arguments],
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
    )


def _commit_in_local_object_db(repository_root: Path, commit: str) -> bool:
    result = _run_git(repository_root, ["cat-file", "-e", f"{commit}^{{commit}}"])
    return result.returncode == 0


def _repository_slug(repository_root: Path) -> str | None:
    result = _run_git(repository_root, ["remote", "get-url", "origin"])
    if result.returncode != 0:
        return None
    remote = result.stdout.strip()
    match = re.search(r"github\.com[:/]([^/]+)/([^/]+?)(?:\.git)?$", remote)
    if not match:
        return None
    return f"{match.group(1)}/{match.group(2)}"


def _api_is_available() -> bool:
    return bool(
        os.environ.get("GH_TOKEN", "").strip()
        or os.environ.get("GITHUB_TOKEN", "").strip()
    )


def _gh_api_json(repository_root: Path, endpoint: str) -> tuple[str, str]:
    slug = _repository_slug(repository_root)
    if slug is None or not _api_is_available():
        return "unverifiable", "GitHub repository slug is unavailable or GH_TOKEN is not set"
    try:
        result = subprocess.run(
            ["gh", "api", f"repos/{slug}/{endpoint}"],
            capture_output=True,
            text=True,
            timeout=30,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        return "unverifiable", str(error)
    if result.returncode == 0:
        return "present", result.stdout.strip()
    detail = (result.stderr or result.stdout).strip()
    if (
        re.search(r"\bHTTP\s+404\b|\bNot Found\b", detail, re.IGNORECASE)
        or (
            re.search(r"\bHTTP\s+422\b", detail, re.IGNORECASE)
            and "no commit found" in detail.lower()
        )
    ):
        return "absent", detail or "GitHub API confirmed the object does not exist"
    return "unverifiable", detail or "GitHub API request failed"


def _api_commit_status(repository_root: Path, commit: str) -> str:
    cache_key = (str(repository_root), commit)
    if cache_key not in COMMIT_CACHE:
        status, _ = _gh_api_json(repository_root, f"commits/{commit}")
        COMMIT_CACHE[cache_key] = status
    return COMMIT_CACHE[cache_key]


def _resolve_commit(repository_root: Path, commit: str) -> str:
    if _commit_in_local_object_db(repository_root, commit):
        return "present"
    return _api_commit_status(repository_root, commit)


def _api_ci_run_status(repository_root: Path, run_id: str) -> tuple[str, str | None]:
    cache_key = (str(repository_root), run_id)
    if cache_key not in CI_RUN_CACHE:
        status, payload = _gh_api_json(repository_root, f"actions/runs/{run_id}")
        head_sha: str | None = None
        if status == "present":
            try:
                candidate = str(json.loads(payload)["head_sha"]).lower()
                if SHA_RE.fullmatch(candidate):
                    head_sha = candidate
            except (json.JSONDecodeError, KeyError, TypeError):
                status = "unverifiable"
        CI_RUN_CACHE[cache_key] = (status, head_sha)
    return CI_RUN_CACHE[cache_key]


def _machine_inventory_errors(
    data: Any,
    repository_root: Path,
    markdown_records: dict[str, str],
    markdown_counts: dict[str, int],
    markdown_verified_listing: str,
) -> tuple[list[str], dict[str, str]]:
    errors: list[str] = []
    machine_statuses: dict[str, str] = {}
    if not isinstance(data, dict):
        return ["ALL mandatory items: ci/inventory.json must contain a JSON object."], machine_statuses
    if data.get("schema_version") != 1:
        errors.append("ALL mandatory items: ci/inventory.json schema_version must equal 1.")

    snapshot_commit = data.get("verified_at_commit")
    if not isinstance(snapshot_commit, str) or not SHA_RE.fullmatch(snapshot_commit):
        errors.append(
            "ALL mandatory items: ci/inventory.json verified_at_commit must be 40 lowercase hexadecimal characters."
        )
    else:
        snapshot_status = _resolve_commit(repository_root, snapshot_commit)
        if snapshot_status == "absent":
            errors.append(
                f"ALL mandatory items: verified_at_commit {snapshot_commit} is absent from both "
                "the checkout and GitHub API (does not exist)."
            )
        elif snapshot_status == "unverifiable":
            errors.append(
                f"ALL mandatory items: verified_at_commit {snapshot_commit} could not be verified: "
                "it is absent from the checkout and the GitHub API was unavailable or unauthenticated. "
                "Use a full-history checkout or authenticated gh with GH_TOKEN."
            )

    mandatory = data.get("mandatory")
    if not isinstance(mandatory, list):
        return errors + ["ALL mandatory items: ci/inventory.json mandatory must be a list."], machine_statuses

    ids = [item.get("id") for item in mandatory if isinstance(item, dict)]
    duplicates = sorted(item_id for item_id, count in Counter(ids).items() if count > 0 and count > 1)
    if duplicates:
        errors.append(f"ALL mandatory items: duplicate inventory IDs {duplicates}.")
    unknown = sorted(item_id for item_id in ids if item_id not in EXPECTED_GATE_IDS)
    for item_id in unknown:
        errors.append(f"{item_id}: unknown mandatory inventory ID.")
    missing = sorted(EXPECTED_GATE_IDS - set(ids))
    for item_id in missing:
        errors.append(f"{item_id}: missing mandatory inventory record.")
    if len(mandatory) != EXPECTED_TOTAL:
        errors.append(
            f"ALL mandatory items: ci/inventory.json mandatory count is {len(mandatory)}; expected {EXPECTED_TOTAL}."
        )

    excluded = data.get("excluded")
    if not isinstance(excluded, list):
        errors.append("ALL mandatory items: ci/inventory.json excluded must be a list.")
        excluded = []
    excluded_ids = [item.get("id") for item in excluded if isinstance(item, dict)]
    for item_id in sorted(EXCLUDED_IDS - set(excluded_ids)):
        errors.append(f"{item_id}: missing exclusion record.")
    for item_id in sorted(set(excluded_ids) - EXCLUDED_IDS):
        errors.append(f"{item_id}: unknown exclusion ID.")
    for item in excluded:
        if not isinstance(item, dict):
            errors.append(f"{item.get('id', 'unknown exclusion')}: exclusion record must be an object.")
            continue
        item_id = item.get("id")
        reason = item.get("reason")
        if not isinstance(reason, str) or not reason.strip():
            errors.append(f"{item_id}: exclusion reason must be non-empty.")

    for item in mandatory:
        if not isinstance(item, dict):
            errors.append("ALL mandatory items: every mandatory record must be an object.")
            continue
        item_id = item.get("id")
        if not isinstance(item_id, str) or item_id not in EXPECTED_GATE_IDS:
            continue
        status = item.get("status")
        scope_class = item.get("scope_class")
        summary = item.get("summary")
        acceptance = item.get("acceptance")
        evidence = item.get("evidence")
        if status not in VALID_STATUSES:
            errors.append(f"{item_id}: invalid status {status!r}.")
        else:
            machine_statuses[item_id] = status
        if scope_class not in VALID_SCOPE_CLASSES:
            errors.append(f"{item_id}: invalid scope_class {scope_class!r}.")
        if not isinstance(summary, str) or not summary.strip():
            errors.append(f"{item_id}: summary must state the delivered state or exact missing evidence.")
        if not isinstance(acceptance, str) or not acceptance.strip():
            errors.append(f"{item_id}: acceptance criterion must be non-empty.")
        if status == "Partial" and isinstance(summary, str) and not re.search(
            r"\b(?:missing|no|not|requires?|required|pending|absent|without|lacks?)\b",
            summary,
            re.IGNORECASE,
        ):
            errors.append(
                f"{item_id}: Partial summary must name the missing evidence or exact unresolved condition."
            )
        if status == "Approved-for-Deferral" and scope_class not in {"Optional", "Out-of-scope"}:
            errors.append(
                f"{item_id}: Approved-for-Deferral is allowed only for Optional or Out-of-scope scope."
            )
        if status == "Blocked" and isinstance(summary, str):
            if not re.search(r"\b(?:requires?|required|missing|owner|pending|absent)\b", summary, re.IGNORECASE):
                errors.append(f"{item_id}: Blocked summary must name the missing external resource or input.")
        if not isinstance(evidence, dict):
            errors.append(f"{item_id}: evidence must be an object.")
            continue
        for field in ("source", "test"):
            value = evidence.get(field)
            if not isinstance(value, list) or any(not isinstance(entry, str) for entry in value):
                errors.append(f"{item_id}: evidence.{field} must be a list of strings.")
        for field in ("command", "result", "commit"):
            if not isinstance(evidence.get(field), str):
                errors.append(f"{item_id}: evidence.{field} must be a string.")
        if evidence.get("ci_run") is not None and not isinstance(evidence.get("ci_run"), (str, int)):
            errors.append(f"{item_id}: evidence.ci_run must be a run identifier or null.")
        if status != "Verified":
            continue

        source_paths = evidence.get("source", [])
        test_names = evidence.get("test", [])
        if not isinstance(source_paths, list) or not source_paths:
            errors.append(f"{item_id}: Verified evidence must cite at least one existing source path.")
        source_texts: list[str] = []
        for relative in source_paths if isinstance(source_paths, list) else []:
            if not isinstance(relative, str) or not relative.strip():
                errors.append(f"{item_id}: Verified source path must be non-empty.")
                continue
            path = repository_root / relative
            if not path.is_file():
                errors.append(f"{item_id}: source path does not exist: {relative}.")
                continue
            try:
                source_texts.append(path.read_text(encoding="utf-8"))
            except (OSError, UnicodeDecodeError):
                errors.append(f"{item_id}: source path is not readable UTF-8 text: {relative}.")
        if not isinstance(test_names, list) or not test_names:
            errors.append(f"{item_id}: Verified evidence must name at least one test.")
        for test_name in test_names if isinstance(test_names, list) else []:
            if not isinstance(test_name, str) or not test_name.strip():
                errors.append(f"{item_id}: named test must be non-empty.")
                continue
            if not any(test_name in text for text in source_texts):
                errors.append(f"{item_id}: named test is not present in any cited source file: {test_name}.")
        if not isinstance(evidence.get("command"), str) or not evidence["command"].strip():
            errors.append(f"{item_id}: Verified evidence.command must be an exact non-empty command.")
        result = evidence.get("result")
        if not isinstance(result, str) or not result.strip():
            errors.append(f"{item_id}: Verified evidence.result must state the observed result.")
        commit = evidence.get("commit")
        if not isinstance(commit, str) or not SHA_RE.fullmatch(commit):
            errors.append(f"{item_id}: Verified evidence.commit must be 40 lowercase hexadecimal characters.")
        else:
            commit_status = _resolve_commit(repository_root, commit)
            if commit_status == "absent":
                errors.append(
                    f"{item_id}: evidence commit is absent from both the checkout and GitHub API "
                    f"(does not exist): {commit}."
                )
            elif commit_status == "unverifiable":
                errors.append(
                    f"{item_id}: evidence commit could not be verified: it is absent from the checkout "
                    "and the GitHub API was unavailable or unauthenticated. Use a full-history checkout "
                    f"or authenticated gh with GH_TOKEN: {commit}."
                )
        run_id = evidence.get("ci_run")
        if run_id is None:
            if not isinstance(result, str) or not re.search(r"exit(?:\s+code)?\s+0", result, re.IGNORECASE):
                errors.append(
                    f"{item_id}: evidence.ci_run is null, so evidence.result must state the locally observed exit 0 status."
                )
        else:
            run_text = str(run_id)
            if not RUN_RE.fullmatch(run_text):
                errors.append(f"{item_id}: evidence.ci_run must be a real positive run identifier or null.")
            else:
                run_status, run_head = _api_ci_run_status(repository_root, run_text)
                if run_status == "absent":
                    errors.append(
                        f"{item_id}: evidence.ci_run {run_text} does not exist "
                        "(GitHub API returned HTTP 404)."
                    )
                elif run_status == "unverifiable" or run_head is None:
                    errors.append(
                        f"{item_id}: evidence.ci_run {run_text} could not be verified because the "
                        "GitHub API was unavailable or unauthenticated. Use authenticated gh with GH_TOKEN."
                    )
                elif isinstance(commit, str) and SHA_RE.fullmatch(commit) and run_head != commit:
                    errors.append(
                        f"{item_id}: evidence.ci_run {run_text} is for commit {run_head}, not evidence commit {commit}."
                    )

    for item_id in sorted(EXPECTED_GATE_IDS):
        machine_status = machine_statuses.get(item_id)
        markdown_status = markdown_records.get(item_id)
        if machine_status is not None and markdown_status != machine_status:
            errors.append(
                f"{item_id}: Markdown status {markdown_status!r} disagrees with machine status {machine_status!r}."
            )

    machine_counts = Counter(machine_statuses.values())
    for status in ("Verified", "Partial", "Accepted", "Blocked", "Approved-for-Deferral"):
        actual = machine_counts.get(status, 0)
        stated = markdown_counts.get(status)
        if stated != actual:
            affected = sorted(
                item_id for item_id, item_status in machine_statuses.items() if item_status == status
            )
            errors.append(
                f"ALL mandatory items ({', '.join(affected) if affected else status}): "
                f"Markdown {status} count {stated!r} does not equal machine count {actual}."
            )
    if markdown_counts.get("Total") != EXPECTED_TOTAL:
        errors.append(
            f"ALL mandatory items ({', '.join(sorted(EXPECTED_GATE_IDS))}): "
            f"Markdown Total {markdown_counts.get('Total')!r} must equal {EXPECTED_TOTAL}."
        )

    machine_verified = {
        item_id for item_id, status in machine_statuses.items() if status == "Verified"
    }
    listed_verified, listing_errors = expand_identifier_listing(markdown_verified_listing)
    errors.extend(listing_errors)
    if listed_verified != machine_verified:
        errors.append(
            "ALL mandatory items ("
            + ", ".join(sorted(machine_verified))
            + "): Verified summary IDs disagree with ci/inventory.json; "
            f"missing={sorted(machine_verified - listed_verified)}, "
            f"extra={sorted(listed_verified - machine_verified)}."
        )
    return errors, machine_statuses


def _generated_markdown_errors(
    repository_root: Path,
    inventory_path: Path,
    machine_inventory_path: Path,
    affected_ids: list[str],
) -> list[str]:
    generator = repository_root / "ci" / "generate-inventory.py"
    try:
        result = subprocess.run(
            [
                sys.executable,
                str(generator),
                "--json",
                str(machine_inventory_path),
                "--markdown",
                str(inventory_path),
                "--check",
            ],
            capture_output=True,
            text=True,
            timeout=30,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        return [
            f"ALL mandatory items ({', '.join(affected_ids)}): generated Markdown check could not run: {error}."
        ]
    if result.returncode != 0:
        detail = result.stderr.strip() or result.stdout.strip() or "generator returned a non-zero exit status"
        return [f"ALL mandatory items ({', '.join(affected_ids)}): generated Markdown drifted: {detail}"]
    return []


def validate_inventory(
    inventory_path: Path,
    repository_root: Path | None = None,
    machine_inventory_path: Path | None = None,
) -> dict[str, Any]:
    content = inventory_path.read_text(encoding="utf-8")
    records, errors = parse_status_records(content)
    summary_counts, verified_listing, summary_errors = parse_summary(content)
    errors.extend(summary_errors)

    expected_records = EXPECTED_GATE_IDS | EXCLUDED_IDS
    present_records = set(records)
    missing = sorted(expected_records - present_records)
    unexpected = sorted(present_records - expected_records)
    if missing:
        errors.append(f"Missing requirement status records: {missing}.")
    if unexpected:
        errors.append(f"Unexpected requirement status records: {unexpected}.")

    for item_id in sorted(EXPECTED_GATE_IDS):
        status = records.get(item_id)
        if status not in VALID_STATUSES:
            errors.append(f"{item_id} has unsupported or missing status {status!r}.")

    for item_id, expected_status in EXCLUSION_STATUS.items():
        if records.get(item_id) != expected_status:
            errors.append(f"{item_id} must have exclusion status {expected_status!r}.")

    actual_counts = Counter(records.get(item_id) for item_id in EXPECTED_GATE_IDS)
    for label in ("Verified", "Partial", "Accepted", "Blocked", "Approved-for-Deferral"):
        actual = actual_counts.get(label, 0)
        if summary_counts.get(label, 0) != actual:
            affected = sorted(
                item_id for item_id in EXPECTED_GATE_IDS if records.get(item_id) == label
            )
            errors.append(
                f"ALL mandatory items ({', '.join(affected) if affected else label}): "
                f"Summary {label} count is {summary_counts.get(label)!r}; records contain {actual}."
            )
    if summary_counts.get("Total") != EXPECTED_TOTAL:
        errors.append(f"Summary Total must equal {EXPECTED_TOTAL}; got {summary_counts.get('Total')!r}.")

    listed_verified, listing_errors = expand_identifier_listing(verified_listing)
    errors.extend(listing_errors)
    actual_verified = {
        item_id for item_id in EXPECTED_GATE_IDS if records.get(item_id) == "Verified"
    }
    if listed_verified != actual_verified:
        errors.append(
            "ALL mandatory items ("
            + ", ".join(sorted(actual_verified))
            + "): Verified summary IDs disagree with status records; "
            f"missing={sorted(actual_verified - listed_verified)}, "
            f"extra={sorted(listed_verified - actual_verified)}."
        )

    detail_sections = (
        ("Verified", "## Verified Items"),
        ("Partial", "## Partial Items"),
        ("Accepted", "## Accepted Items"),
        ("Blocked", "## Blocked Items"),
        ("Approved-for-Deferral", "## Approved-for-Deferral Items"),
        ("N/A", "## Excluded Identifiers"),
    )
    for status, heading in detail_sections:
        if status == "Approved-for-Deferral" and not any(
            actual == status for actual in records.values()
        ) and heading not in content:
            continue
        detail_ids, detail_errors = parse_detail_ids(content, heading)
        errors.extend(detail_errors)
        expected_ids = {
            item_id for item_id, actual in records.items()
            if (actual == status if status != "N/A" else actual.startswith("N/A"))
        }
        if set(detail_ids) != expected_ids:
            errors.append(
                f"{heading} IDs disagree with status records: "
                f"missing={sorted(expected_ids - set(detail_ids))}, "
                f"extra={sorted(set(detail_ids) - expected_ids)}."
            )

    if repository_root is not None:
        errors.extend(source_evidence_errors(repository_root))

    machine_statuses: dict[str, str] = {}
    if repository_root is not None:
        resolved_machine_path = machine_inventory_path or repository_root / "ci" / "inventory.json"
        try:
            machine_data = json.loads(resolved_machine_path.read_text(encoding="utf-8"))
        except FileNotFoundError:
            errors.append(
                "ALL mandatory items: machine-readable inventory is missing: "
                f"{resolved_machine_path}."
            )
            machine_data = None
        except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
            errors.append(
                "ALL mandatory items: machine-readable inventory cannot be parsed: "
                f"{resolved_machine_path}: {error}."
            )
            machine_data = None
        if machine_data is not None:
            machine_errors, machine_statuses = _machine_inventory_errors(
                machine_data,
                repository_root,
                records,
                summary_counts,
                verified_listing,
            )
            errors.extend(machine_errors)
            errors.extend(
                _generated_markdown_errors(
                    repository_root,
                    inventory_path,
                    resolved_machine_path,
                    sorted(EXPECTED_GATE_IDS),
                )
            )

    verified_ids = sorted(actual_verified)
    accepted_ids = sorted(i for i in EXPECTED_GATE_IDS if records.get(i) == "Accepted")
    blocked_ids = sorted(i for i in EXPECTED_GATE_IDS if records.get(i) == "Blocked")
    partial_ids = sorted(i for i in EXPECTED_GATE_IDS if records.get(i) == "Partial")
    all_verified = (
        not errors
        and len(verified_ids) == EXPECTED_TOTAL
        and not accepted_ids
        and not blocked_ids
        and not partial_ids
        and present_records == expected_records
    )
    return {
        "passed": not errors,
        "all_verified": all_verified,
        "mandatory_total": EXPECTED_TOTAL,
        "verified_count": len(verified_ids),
        "verified_ids": verified_ids,
        "accepted_ids": accepted_ids,
        "blocked_ids": blocked_ids,
        "partial_ids": partial_ids,
        "machine_statuses": machine_statuses,
        "excluded_ids": sorted(EXCLUDED_IDS),
        "errors": errors,
    }


def render_report(result: dict[str, Any]) -> str:
    lines = [
        "OMNI STRICT FIRST-STAGE INVENTORY VALIDATION",
        f"Mandatory denominator: {result['mandatory_total']}",
        f"Verified: {result['verified_count']}",
        f"Accepted: {result['accepted_ids']}",
        f"Blocked: {result['blocked_ids']}",
        f"Partial: {result['partial_ids']}",
        f"Excluded (not counted): {result['excluded_ids']}",
        "",
    ]
    if result["passed"]:
        if result["all_verified"]:
            lines.extend([
                "RESULT: PASS — all 26 mandatory records are Verified.",
                "This is not formal owner approval or production signing qualification.",
            ])
        else:
            lines.extend([
                "RESULT: PASS — inventory records and evidence bindings are internally valid.",
                "GATE READINESS: NOT MET — one or more mandatory records remain Partial, Accepted, or Blocked.",
            ])
    else:
        lines.append("RESULT: FAIL — inventory and/or source-backed evidence is incomplete.")
        lines.extend(f"- {error}" for error in result["errors"])
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inventory", type=Path, default=Path("IMPLEMENTATION_INVENTORY.md"))
    parser.add_argument("--root", type=Path, default=Path("."))
    parser.add_argument("--machine-inventory", type=Path)
    parser.add_argument("--json", action="store_true", help="Print the machine-readable result.")
    parser.add_argument(
        "--informational",
        action="store_true",
        help="Always exit 0 after reporting; for non-gating readiness summaries only.",
    )
    args = parser.parse_args()
    result = validate_inventory(args.inventory, args.root, args.machine_inventory)
    print(render_report(result))
    if args.json:
        print(json.dumps(result, sort_keys=True))
    return 0 if result["passed"] or args.informational else 1


if __name__ == "__main__":
    sys.exit(main())
