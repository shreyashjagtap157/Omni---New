#!/usr/bin/env python3
"""Named checks for the required structure and citations in Omni's discrepancy register."""

from __future__ import annotations

import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
REGISTER_PATH = ROOT / "DISCREPANCY_REGISTER.md"
INVENTORY_PATH = ROOT / "IMPLEMENTATION_INVENTORY.md"
EXPECTED_ENTRY_IDS = tuple(f"D-{number:03d}" for number in range(1, 8))

ENTRY_HEADING_RE = re.compile(r"^## Entry (D-\d{3}):\s*(.+)$", re.MULTILINE)
MARKER_RE = re.compile(r"^\*\*([^*\n]+):\*\*", re.MULTILINE)
RUN_REFERENCE_RE = re.compile(
    r"(?i)\bruns?\s+(?:identifier\s+)?`([^`\n]+)`|\bruns?\s+(?:identifier\s+)?([0-9]+)\b"
)
EXPLICIT_COMMIT_RE = re.compile(
    r"(?i)\b(?:commit|head)\s+(?:(?:id|sha|identity)\s+)?`?([0-9a-fA-F]{7,40})`?"
)
HEAD_FIELD_RE = re.compile(r"(?im)^\*\*HEAD:\*\*(.*)$")
HEAD_PARENTHETICAL_COMMIT_RE = re.compile(
    r"`?([A-Za-z0-9_-]+)`?\s+\((?:branch|main)\)"
)
BRANCH_MAIN_CLAIM_RE = re.compile(
    r"(?im)^\*\*Branch:\*\*.*?\bmain\s+@\s*`?([0-9a-fA-F]{7,40})\)?"
)
HEAD_MAIN_CLAIM_RE = re.compile(
    r"(?im)^\*\*HEAD:\*\*.*?`?([0-9a-fA-F]{7,40})\)?\s+\(main\)"
)
CANONICAL_MAIN_CLAIM_RE = re.compile(
    r"(?im)\bcanonical\s+main\b[^\n]*?`?([A-Za-z0-9_-]+)`?"
)


class DiscrepancyRegisterTests(unittest.TestCase):
    def register_text(self) -> str:
        if not REGISTER_PATH.is_file():
            self.fail(f"DISCREPANCY_REGISTER.md is missing at {REGISTER_PATH}.")
        text = REGISTER_PATH.read_text(encoding="utf-8")
        if not text.strip():
            self.fail("DISCREPANCY_REGISTER.md is empty.")
        return text

    def entries(self, text: str) -> list[tuple[str, str, str]]:
        matches = list(ENTRY_HEADING_RE.finditer(text))
        entries: list[tuple[str, str, str]] = []
        for index, match in enumerate(matches):
            end = matches[index + 1].start() if index + 1 < len(matches) else len(text)
            entries.append((match.group(1), match.group(2), text[match.end():end]))
        return entries

    def test_required_entry_ids_are_exact(self) -> None:
        text = self.register_text()
        entries = self.entries(text)
        actual_ids = [entry_id for entry_id, _, _ in entries]

        duplicates = sorted({entry_id for entry_id in actual_ids if actual_ids.count(entry_id) > 1})
        if duplicates:
            self.fail(f"Duplicate discrepancy entry heading(s): {', '.join(duplicates)}.")

        missing = sorted(set(EXPECTED_ENTRY_IDS) - set(actual_ids))
        extra = sorted(set(actual_ids) - set(EXPECTED_ENTRY_IDS))
        if missing or extra:
            self.fail(
                "Required discrepancy entry set changed: "
                f"missing={missing or 'none'}, unexpected={extra or 'none'}; "
                f"expected={list(EXPECTED_ENTRY_IDS)}."
            )
        if actual_ids != list(EXPECTED_ENTRY_IDS):
            self.fail(
                "Required discrepancy entries are out of order: "
                f"actual={actual_ids}, expected={list(EXPECTED_ENTRY_IDS)}."
            )

    def test_entries_have_status_and_resolution_fields(self) -> None:
        text = self.register_text()
        for entry_id, _, body in self.entries(text):
            labels = [match.group(1).strip() for match in MARKER_RE.finditer(body)]
            normalized = [label.casefold() for label in labels]

            has_status = any(
                label == "classification" or label.endswith(" status")
                for label in normalized
            )
            if not has_status:
                self.fail(
                    f"{entry_id}: missing a status or classification field; "
                    f"found fields={labels or ['none']}."
                )

            has_resolution = any(
                label.startswith("decision")
                or label.startswith("resolution")
                or label.startswith("linux resolution")
                for label in normalized
            )
            if not has_resolution:
                self.fail(
                    f"{entry_id}: missing a resolution/decision field or an explicit "
                    f"open-resolution statement; found fields={labels or ['none']}."
                )

    def test_d007_run_identifiers_are_well_formed(self) -> None:
        text = self.register_text()
        entries = {entry_id: body for entry_id, _, body in self.entries(text)}
        if "D-007" not in entries:
            self.fail("D-007: required discrepancy entry is missing from the register.")

        identifiers: set[str] = set()
        for match in RUN_REFERENCE_RE.finditer(entries["D-007"]):
            identifier = match.group(1) or match.group(2)
            if identifier is not None:
                identifiers.add(identifier)

        if not identifiers:
            self.fail("D-007: no GitHub Actions run identifier was found to validate.")

        for identifier in sorted(identifiers):
            if not re.fullmatch(r"[0-9]{10,20}", identifier):
                self.fail(
                    f"D-007: cited GitHub Actions run identifier '{identifier}' is not "
                    "a 10-20 digit numeric identifier."
                )

    def test_cited_commits_exist(self) -> None:
        text = self.register_text()
        references: list[tuple[str, str]] = []

        head_match = HEAD_FIELD_RE.search(text)
        if head_match:
            for commit in HEAD_PARENTHETICAL_COMMIT_RE.findall(head_match.group(1)):
                references.append(("register header", commit))

        for entry_id, _, body in self.entries(text):
            for commit in EXPLICIT_COMMIT_RE.findall(body):
                references.append((entry_id, commit))

        if not references:
            self.fail("Register: no explicit commit citations were found to validate.")

        for entry_id, commit in references:
            if not re.fullmatch(r"[0-9a-fA-F]{7,40}", commit):
                self.fail(
                    f"{entry_id}: cited commit '{commit}' is not a 7-40 character Git commit ID."
                )
            result = subprocess.run(
                ["git", "-C", str(ROOT), "cat-file", "-e", f"{commit}^{{commit}}"],
                capture_output=True,
                text=True,
                check=False,
            )
            if result.returncode != 0:
                self.fail(
                    f"{entry_id}: cited commit '{commit}' does not exist in this repository."
                )

    def test_canonical_main_snapshot_is_not_stale(self) -> None:
        text = self.register_text()
        claims: list[str] = []
        for pattern in (
            BRANCH_MAIN_CLAIM_RE,
            HEAD_MAIN_CLAIM_RE,
            CANONICAL_MAIN_CLAIM_RE,
        ):
            claims.extend(pattern.findall(text))

        if not claims:
            self.fail("Register header: no canonical main commit claim was found to validate.")

        origin_main_result = subprocess.run(
            ["git", "-C", str(ROOT), "rev-parse", "--verify", "origin/main^{commit}"],
            capture_output=True,
            text=True,
            check=False,
        )
        if origin_main_result.returncode != 0:
            self.fail(
                "Register header: cannot validate canonical main claims because "
                "origin/main is unavailable in this checkout."
            )
        origin_main = origin_main_result.stdout.strip()

        for claim in claims:
            if not re.fullmatch(r"[0-9a-fA-F]{7,40}", claim):
                self.fail(
                    f"Register header: canonical main claim '{claim}' is not a Git commit ID."
                )
            ancestor = subprocess.run(
                ["git", "-C", str(ROOT), "merge-base", "--is-ancestor", claim, origin_main],
                capture_output=True,
                text=True,
                check=False,
            )
            if ancestor.returncode != 0:
                self.fail(
                    f"Register header: stale canonical main commit '{claim}' is not an "
                    f"ancestor of origin/main ({origin_main})."
                )

    def test_cross_record_identifiers_are_consistent(self) -> None:
        text = self.register_text()
        if not INVENTORY_PATH.is_file():
            self.fail(f"IMPLEMENTATION_INVENTORY.md is missing at {INVENTORY_PATH}.")
        inventory = INVENTORY_PATH.read_text(encoding="utf-8")
        inventory_ids = set(re.findall(r"\bCOMP-\d{3}\b", inventory))

        for entry_id, _, body in self.entries(text):
            for inventory_id in sorted(set(re.findall(r"\bCOMP-\d{3}\b", body))):
                if inventory_id not in inventory_ids:
                    self.fail(
                        f"{entry_id}: cross-record inventory ID '{inventory_id}' is absent "
                        "from IMPLEMENTATION_INVENTORY.md."
                    )

            for referenced_entry in sorted(set(re.findall(r"\bD-\d{3}\b", body))):
                if referenced_entry not in EXPECTED_ENTRY_IDS:
                    self.fail(
                        f"{entry_id}: cross-reference '{referenced_entry}' is not a required "
                        "discrepancy entry."
                    )


if __name__ == "__main__":
    unittest.main(verbosity=2)
