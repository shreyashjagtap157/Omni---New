#!/usr/bin/env python3
"""Regression tests for Omni's strict fixed-denominator inventory validator."""

from __future__ import annotations

import copy
import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
VALIDATOR_PATH = ROOT / "ci" / "validate-inventory-strict.py"
GENERATOR_PATH = ROOT / "ci" / "generate-inventory.py"
MACHINE_INVENTORY_PATH = ROOT / "ci" / "inventory.json"
SPEC = importlib.util.spec_from_file_location("omni_inventory_validator", VALIDATOR_PATH)
assert SPEC is not None and SPEC.loader is not None
VALIDATOR = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = VALIDATOR
SPEC.loader.exec_module(VALIDATOR)


def make_inventory(status_overrides: dict[str, str] | None = None) -> str:
    statuses = {item_id: "Verified" for item_id in VALIDATOR.EXPECTED_GATE_IDS}
    statuses.update({
        "COMP-017": "N/A (duplicate of COMP-011; not a separate mandatory requirement)",
        "COMP-018": "N/A (identifier does not exist)",
    })
    if status_overrides:
        statuses.update(status_overrides)

    counts = {
        status: sum(statuses[item_id] == status for item_id in VALIDATOR.EXPECTED_GATE_IDS)
        for status in ("Verified", "Partial", "Accepted", "Blocked")
    }
    verified_listing = ", ".join(
        sorted(item_id for item_id in VALIDATOR.EXPECTED_GATE_IDS if statuses[item_id] == "Verified")
    )

    def rows_for(wanted: str, heading: str) -> str:
        del heading
        return "\n".join(
            f"| {item_id} | Item {item_id} | Path | Evidence | {wanted} |"
            for item_id in sorted(VALIDATOR.EXPECTED_GATE_IDS)
            if statuses[item_id] == wanted
        )

    verified_rows = rows_for("Verified", "Verified")
    partial_rows = rows_for("Partial", "Partial")
    accepted_rows = rows_for("Accepted", "Accepted")
    blocked_rows = rows_for("Blocked", "Blocked")
    excluded_rows = "\n".join(
        f"| {item_id} | Excluded | {statuses[item_id]} |"
        for item_id in sorted(VALIDATOR.EXCLUDED_IDS)
    )
    status_rows = "\n".join(
        f"| {item_id} | {statuses[item_id]} |" for item_id in sorted(statuses)
    )

    return f"""# Fixture

## Summary

| Category | Count | Items |
|---|---:|---|
| Verified | {counts['Verified']} | {verified_listing} |
| Partial | {counts['Partial']} | |
| Accepted | {counts['Accepted']} | |
| Blocked | {counts['Blocked']} | |
| **Total** | **26** | Mandatory |

## Verified Items (26)

| ID | Item | Path | Evidence | Status |
|---|---|---|---|---|
{verified_rows}

## Partial Items

| ID | Item | Path | Evidence | Status |
|---|---|---|---|---|
{partial_rows}

## Accepted Items

| ID | Item | Path | Status | Notes |
|---|---|---|---|---|
{accepted_rows}

## Blocked Items

| ID | Item | Path | Block Reason |
|---|---|---|---|
{blocked_rows}

## Excluded Identifiers

| ID | Item | Reason |
|---|---|---|
{excluded_rows}

## Requirement Identifier Status Summary

| ID | Status |
|---|---|
{status_rows}
"""


class StrictInventoryTests(unittest.TestCase):
    def write_inventory(self, content: str) -> tuple[tempfile.TemporaryDirectory, Path]:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        path = Path(temporary.name) / "IMPLEMENTATION_INVENTORY.md"
        path.write_text(content, encoding="utf-8")
        return temporary, path

    def live_machine_data(self) -> dict:
        return json.loads(MACHINE_INVENTORY_PATH.read_text(encoding="utf-8"))

    def validate_machine_fixture(
        self,
        data: dict,
        markdown_transform=None,
    ) -> dict:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        directory = Path(temporary.name)
        json_path = directory / "inventory.json"
        markdown_path = directory / "IMPLEMENTATION_INVENTORY.md"
        json_path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
        markdown_path.write_text(
            "# Fixture\n\n"
            "<!-- BEGIN GENERATED INVENTORY: DO NOT EDIT -->\n"
            "<!-- END GENERATED INVENTORY: DO NOT EDIT -->\n",
            encoding="utf-8",
        )
        generated = subprocess.run(
            [
                sys.executable,
                str(GENERATOR_PATH),
                "--json",
                str(json_path),
                "--markdown",
                str(markdown_path),
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(generated.returncode, 0, generated.stderr)
        if markdown_transform is not None:
            content = markdown_path.read_text(encoding="utf-8")
            markdown_path.write_text(markdown_transform(content), encoding="utf-8")
        return VALIDATOR.validate_inventory(markdown_path, ROOT, json_path)

    @staticmethod
    def item(data: dict, item_id: str) -> dict:
        return next(item for item in data["mandatory"] if item["id"] == item_id)

    def test_exact_26_verified_records_pass_without_source_tree_check(self) -> None:
        _, path = self.write_inventory(make_inventory())
        result = VALIDATOR.validate_inventory(path)
        self.assertTrue(result["all_verified"], VALIDATOR.render_report(result))
        self.assertEqual(result["verified_count"], 26)
        self.assertEqual(result["accepted_ids"], [])
        self.assertEqual(result["blocked_ids"], [])

    def test_live_inventory_baseline_22_verified_two_partial_one_accepted_one_blocked_fails(self) -> None:
        _, path = self.write_inventory(make_inventory({
            "COMP-019": "Partial",
            "COMP-020": "Partial",
            "ADR-0002": "Accepted",
            "INST-002": "Blocked",
        }))
        result = VALIDATOR.validate_inventory(path)
        self.assertFalse(result["all_verified"])
        self.assertEqual(result["verified_count"], 22)
        self.assertEqual(result["partial_ids"], ["COMP-019", "COMP-020"])
        self.assertEqual(result["accepted_ids"], ["ADR-0002"])
        self.assertEqual(result["blocked_ids"], ["INST-002"])

    def test_duplicate_comp017_must_remain_an_explicit_exclusion(self) -> None:
        content = make_inventory().replace(
            "N/A (duplicate of COMP-011; not a separate mandatory requirement)",
            "Verified",
        )
        _, path = self.write_inventory(content)
        result = VALIDATOR.validate_inventory(path)
        self.assertFalse(result["all_verified"])
        self.assertTrue(any("COMP-017 must have exclusion status" in error for error in result["errors"]))

    def test_missing_mandatory_record_fails(self) -> None:
        content = make_inventory().replace("| COMP-001 | Verified |\n", "")
        _, path = self.write_inventory(content)
        result = VALIDATOR.validate_inventory(path)
        self.assertFalse(result["all_verified"])
        self.assertTrue(any("COMP-001" in error for error in result["errors"]))

    def test_summary_count_mismatch_fails(self) -> None:
        content = make_inventory().replace("| Verified | 26 |", "| Verified | 25 |")
        _, path = self.write_inventory(content)
        result = VALIDATOR.validate_inventory(path)
        self.assertFalse(result["all_verified"])
        self.assertTrue(any("Summary Verified count" in error for error in result["errors"]))

    def test_live_repository_inventory_matches_current_evidence_classification(self) -> None:
        result = VALIDATOR.validate_inventory(ROOT / "IMPLEMENTATION_INVENTORY.md", ROOT)
        self.assertFalse(result["all_verified"])
        self.assertTrue(result["passed"], VALIDATOR.render_report(result))
        self.assertEqual(result["mandatory_total"], 26)
        self.assertEqual(result["verified_count"], 14)
        self.assertEqual(result["partial_ids"], [
            "COMP-001", "COMP-002", "COMP-003", "COMP-004", "COMP-012",
            "COMP-013", "COMP-015", "COMP-016", "COMP-020", "COMP-021",
        ])
        self.assertEqual(result["accepted_ids"], ["ADR-0002"])
        self.assertEqual(result["blocked_ids"], ["INST-002"])
        self.assertFalse(any("source evidence is not substantiated" in error for error in result["errors"]))

    def test_comp019_placeholder_sources_are_not_substantiated(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            inventory = root / "IMPLEMENTATION_INVENTORY.md"
            inventory.write_text(make_inventory(), encoding="utf-8")
            for relative in (
                "compiler/omni-pkg/src/main.rs",
                "compiler/omni-build/src/main.rs",
            ):
                path = root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("fn main() { // TODO: Implement\n}\n", encoding="utf-8")
            result = VALIDATOR.validate_inventory(inventory, root)
            self.assertFalse(result["all_verified"])
            self.assertTrue(any("COMP-019 source evidence" in error for error in result["errors"]))

    def test_valid_machine_inventory_passes_all_authority_checks(self) -> None:
        result = VALIDATOR.validate_inventory(ROOT / "IMPLEMENTATION_INVENTORY.md", ROOT, MACHINE_INVENTORY_PATH)
        self.assertTrue(result["passed"], VALIDATOR.render_report(result))
        self.assertEqual(result["verified_count"], 14)
        self.assertEqual(len(result["partial_ids"]), 10)
        self.assertEqual(result["accepted_ids"], ["ADR-0002"])
        self.assertEqual(result["blocked_ids"], ["INST-002"])

        incomplete = self.live_machine_data()
        self.item(incomplete, "COMP-001")["summary"] = "Inventory is complete."
        broken = self.validate_machine_fixture(incomplete)
        self.assertFalse(broken["passed"])
        self.assertTrue(any(
            "COMP-001" in error and "Partial summary must name" in error
            for error in broken["errors"]
        ))

    def test_missing_source_path_fails_with_item_id(self) -> None:
        data = self.live_machine_data()
        self.item(data, "COMP-005")["evidence"]["source"] = ["ci/does-not-exist.ps1"]
        result = self.validate_machine_fixture(data)
        self.assertFalse(result["passed"])
        self.assertTrue(any("COMP-005" in error and "source path does not exist" in error for error in result["errors"]))

    def test_missing_named_test_fails_with_item_id(self) -> None:
        data = self.live_machine_data()
        self.item(data, "COMP-005")["evidence"]["test"] = ["definitely_missing_test_name"]
        result = self.validate_machine_fixture(data)
        self.assertFalse(result["passed"])
        self.assertTrue(any("COMP-005" in error and "named test is not present" in error for error in result["errors"]))

    def test_empty_command_fails_with_item_id(self) -> None:
        data = self.live_machine_data()
        self.item(data, "COMP-005")["evidence"]["command"] = ""
        result = self.validate_machine_fixture(data)
        self.assertFalse(result["passed"])
        self.assertTrue(any("COMP-005" in error and "command" in error for error in result["errors"]))

    def test_malformed_commit_fails_with_item_id(self) -> None:
        data = self.live_machine_data()
        self.item(data, "COMP-005")["evidence"]["commit"] = "not-a-sha"
        result = self.validate_machine_fixture(data)
        self.assertFalse(result["passed"])
        self.assertTrue(any("COMP-005" in error and "40 lowercase hexadecimal" in error for error in result["errors"]))

    def test_nonexistent_commit_fails_with_item_id(self) -> None:
        data = self.live_machine_data()
        self.item(data, "COMP-005")["evidence"]["commit"] = "0" * 40
        result = self.validate_machine_fixture(data)
        self.assertFalse(result["passed"])
        self.assertTrue(any("COMP-005" in error and "absent from both the checkout and GitHub API" in error for error in result["errors"]))

    def test_stale_total_fails_with_item_ids(self) -> None:
        data = self.live_machine_data()
        result = self.validate_machine_fixture(
            data,
            lambda content: content.replace("| Verified | 14 |", "| Verified | 13 |", 1),
        )
        self.assertFalse(result["passed"])
        self.assertTrue(any("COMP-005" in error and "count" in error for error in result["errors"]))

    def test_unknown_id_fails_with_item_id(self) -> None:
        data = self.live_machine_data()
        unknown = copy.deepcopy(self.item(data, "COMP-005"))
        unknown["id"] = "COMP-099"
        data["mandatory"].append(unknown)
        result = self.validate_machine_fixture(data)
        self.assertFalse(result["passed"])
        self.assertTrue(any("COMP-099" in error and "unknown mandatory inventory ID" in error for error in result["errors"]))

    def test_invalid_status_fails_with_item_id(self) -> None:
        data = self.live_machine_data()
        self.item(data, "COMP-005")["status"] = "Proven"
        result = self.validate_machine_fixture(data)
        self.assertFalse(result["passed"])
        self.assertTrue(any("COMP-005" in error and "invalid status" in error for error in result["errors"]))

    def test_missing_exclusion_fails_with_item_id(self) -> None:
        data = self.live_machine_data()
        data["excluded"] = [item for item in data["excluded"] if item["id"] != "COMP-017"]
        result = self.validate_machine_fixture(data)
        self.assertFalse(result["passed"])
        self.assertTrue(any("COMP-017" in error and "missing exclusion" in error for error in result["errors"]))

    def test_drifted_generated_file_fails_with_item_ids(self) -> None:
        data = self.live_machine_data()
        result = self.validate_machine_fixture(
            data,
            lambda content: content.replace("The pinned Rust 1.95.0 toolchain", "The pinned Rust 1.95.0 toolcha", 1),
        )
        self.assertFalse(result["passed"])
        self.assertTrue(any("COMP-005" in error and "generated Markdown drifted" in error for error in result["errors"]))

    def test_verified_item_with_empty_result_fails_with_item_id(self) -> None:
        data = self.live_machine_data()
        self.item(data, "COMP-005")["evidence"]["result"] = ""
        result = self.validate_machine_fixture(data)
        self.assertFalse(result["passed"])
        self.assertTrue(any("COMP-005" in error and "result" in error for error in result["errors"]))

    @staticmethod
    def matching_run_status(repository_root: Path, run_id: str) -> tuple[str, str]:
        heads = {
            "48831787329": "24b906b6ff9dfd05aa0b83213aaadef124d2f681",
            "49494706383": "b19cb5dbbf311ae1bf4d45759d84b3be4508277a",
        }
        return "present", heads[run_id]

    def test_commit_absent_locally_but_confirmed_by_api_is_accepted(self) -> None:
        data = self.live_machine_data()
        with (
            mock.patch.object(VALIDATOR, "_commit_in_local_object_db", return_value=False),
            mock.patch.object(VALIDATOR, "_api_commit_status", return_value="present"),
            mock.patch.object(
                VALIDATOR,
                "_api_ci_run_status",
                side_effect=self.matching_run_status,
            ),
        ):
            result = self.validate_machine_fixture(data)
        self.assertTrue(result["passed"], VALIDATOR.render_report(result))

    def test_commit_unverifiable_by_checkout_or_api_is_rejected_with_remedy(self) -> None:
        data = self.live_machine_data()
        with (
            mock.patch.object(VALIDATOR, "_commit_in_local_object_db", return_value=False),
            mock.patch.object(VALIDATOR, "_api_commit_status", return_value="unverifiable"),
            mock.patch.object(
                VALIDATOR,
                "_api_ci_run_status",
                side_effect=self.matching_run_status,
            ),
        ):
            result = self.validate_machine_fixture(data)
        self.assertFalse(result["passed"])
        self.assertTrue(any(
            "COMP-005" in error
            and "could not be verified" in error
            and "full-history checkout" in error
            and "GH_TOKEN" in error
            for error in result["errors"]
        ))

    def test_ci_run_for_different_commit_is_rejected(self) -> None:
        data = self.live_machine_data()

        def mismatched_run_status(repository_root: Path, run_id: str) -> tuple[str, str]:
            if run_id == "48831787329":
                return "present", "f" * 40
            return self.matching_run_status(repository_root, run_id)

        with mock.patch.object(
            VALIDATOR,
            "_api_ci_run_status",
            side_effect=mismatched_run_status,
        ):
            result = self.validate_machine_fixture(data)
        self.assertFalse(result["passed"])
        self.assertTrue(any(
            "COMP-005" in error
            and "evidence.ci_run 48831787329 is for commit" in error
            for error in result["errors"]
        ))


if __name__ == "__main__":
    unittest.main(verbosity=2)
