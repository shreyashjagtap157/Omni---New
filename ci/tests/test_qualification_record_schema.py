#!/usr/bin/env python3
"""Regression tests for the release qualification-record JSON schema.

The repository does not provide a Python JSON Schema dependency, so these tests
use a deliberately small validator for the Draft 7 keywords expressed by this
schema. It is not intended to be a general-purpose JSON Schema implementation.
"""

from __future__ import annotations

import copy
from datetime import datetime
import json
from pathlib import Path
import re
import unittest
from urllib.parse import urlparse


ROOT = Path(__file__).resolve().parents[2]
SCHEMA_PATH = ROOT / "spec" / "release" / "qualification-record.schema.json"
RECORD_PATH = ROOT / "spec" / "release" / "qualification-record.json"


class DuplicateKeyError(ValueError):
    """Raised when a JSON object contains the same member name twice."""


def reject_duplicate_keys(pairs: list[tuple[str, object]]) -> dict[str, object]:
    """Build a JSON object while rejecting duplicate member names."""
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise DuplicateKeyError(f"duplicate JSON object key: {key}")
        result[key] = value
    return result


def load_schema() -> dict[str, object]:
    """Parse the schema and reject duplicate keys at every object level."""
    return json.loads(
        SCHEMA_PATH.read_text(encoding="utf-8"),
        object_pairs_hook=reject_duplicate_keys,
    )


def _is_type(value: object, expected: str) -> bool:
    if expected == "object":
        return isinstance(value, dict)
    if expected == "array":
        return isinstance(value, list)
    if expected == "string":
        return isinstance(value, str)
    if expected == "integer":
        return isinstance(value, int) and not isinstance(value, bool)
    if expected == "number":
        return isinstance(value, (int, float)) and not isinstance(value, bool)
    if expected == "boolean":
        return isinstance(value, bool)
    if expected == "null":
        return value is None
    raise AssertionError(f"unsupported schema type: {expected}")


def _validate_format(value: str, expected: str, path: str) -> list[str]:
    if expected == "date-time":
        try:
            parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
        except ValueError:
            return [f"{path}: is not an RFC 3339 date-time"]
        if parsed.tzinfo is None:
            return [f"{path}: date-time must include a UTC offset"]
        return []
    if expected == "uri":
        parsed = urlparse(value)
        if not parsed.scheme:
            return [f"{path}: is not an absolute URI"]
        return []
    raise AssertionError(f"unsupported schema format: {expected}")


def validate_schema(schema: dict[str, object], instance: object, path: str = "$") -> list[str]:
    """Validate the Draft 7 subset used by the qualification-record schema."""
    errors: list[str] = []

    expected_type = schema.get("type")
    if expected_type is not None and not _is_type(instance, expected_type):
        return [f"{path}: expected {expected_type}"]

    if "enum" in schema and instance not in schema["enum"]:
        errors.append(f"{path}: value is not in the allowed enum")

    if isinstance(instance, str) and "pattern" in schema:
        if re.search(schema["pattern"], instance) is None:
            errors.append(f"{path}: does not match {schema['pattern']}")

    if isinstance(instance, str) and "format" in schema:
        errors.extend(_validate_format(instance, schema["format"], path))

    if isinstance(instance, dict):
        required = schema.get("required", [])
        for name in required:
            if name not in instance:
                errors.append(f"{path}: missing required property {name}")

        properties = schema.get("properties", {})
        for name, value in instance.items():
            if name in properties:
                errors.extend(validate_schema(properties[name], value, f"{path}.{name}"))
            elif schema.get("additionalProperties") is False:
                errors.append(f"{path}: unexpected property {name}")

    if isinstance(instance, list):
        if "minItems" in schema and len(instance) < schema["minItems"]:
            errors.append(f"{path}: has fewer than {schema['minItems']} items")
        if "maxItems" in schema and len(instance) > schema["maxItems"]:
            errors.append(f"{path}: has more than {schema['maxItems']} items")
        if schema.get("uniqueItems") is True:
            normalized = [json.dumps(item, sort_keys=True) for item in instance]
            if len(normalized) != len(set(normalized)):
                errors.append(f"{path}: contains duplicate items")
        item_schema = schema.get("items")
        if item_schema is not None:
            for index, item in enumerate(instance):
                errors.extend(validate_schema(item_schema, item, f"{path}[{index}]"))

    for subschema in schema.get("allOf", []):
        errors.extend(validate_schema(subschema, instance, path))

    if "if" in schema:
        condition_errors = validate_schema(schema["if"], instance, path)
        if not condition_errors and "then" in schema:
            errors.extend(validate_schema(schema["then"], instance, path))
        elif condition_errors and "else" in schema:
            errors.extend(validate_schema(schema["else"], instance, path))

    return errors


def validate_record(schema: dict[str, object], record: dict[str, object]) -> list[str]:
    """Apply the schema plus its explicitly described cross-field count rule."""
    errors = validate_schema(schema, record)
    verified_count = record.get("verified_item_count")
    total_count = record.get("total_mandatory_items")
    gaps = record.get("verified_gaps")
    if (
        isinstance(verified_count, int)
        and not isinstance(verified_count, bool)
        and isinstance(total_count, int)
        and not isinstance(total_count, bool)
        and isinstance(gaps, list)
        and verified_count + len(gaps) > total_count
    ):
        errors.append(
            "$.verified_gaps: verified_item_count + len(verified_gaps) "
            "exceeds total_mandatory_items"
        )
    return errors


def pending_record() -> dict[str, object]:
    """Return a synthetic pending record, without owner attestation fields."""
    return {
        "version": "1.1.0",
        "record_version": "1.0.0",
        "commit_sha": "a" * 40,
        "technical_status": "failed",
        "verified_item_count": 23,
        "total_mandatory_items": 26,
        "verified_gaps": ["COMP-020", "INST-002", "ADR-0002"],
        "formal_status": "pending",
        "blocked_reasons": ["Synthetic fixture with unresolved mandatory gaps."],
        "spec_digest": "b" * 64,
        "adr_revision": "ADR-0002 synthetic fixture reference",
    }


def approved_record() -> dict[str, object]:
    """Return a synthetic approved fixture, never an owner-attested record."""
    record = pending_record()
    record.update(
        {
            "technical_status": "passed",
            "verified_item_count": 26,
            "verified_gaps": [],
            "formal_status": "approved",
            "attester": "synthetic-fixture@example.invalid",
            "attestation_date": "2026-12-15T00:00:00Z",
            "blocked_reasons": [],
        }
    )
    return record


class QualificationRecordSchemaTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.schema = load_schema()

    def assert_valid(self, record: dict[str, object]) -> None:
        self.assertEqual([], validate_record(self.schema, record))

    def assert_invalid(self, record: dict[str, object], expected_fragment: str) -> None:
        errors = validate_record(self.schema, record)
        self.assertTrue(errors, "record was unexpectedly accepted")
        self.assertTrue(
            any(expected_fragment in error for error in errors),
            f"expected {expected_fragment!r} in errors: {errors}",
        )

    def test_schema_parses_and_rejects_duplicate_keys(self) -> None:
        self.assertEqual("Omni Foundation Qualification Record", self.schema["title"])
        self.assertEqual(1, sum(key == "if" for key in self.schema))

        with self.assertRaises(DuplicateKeyError):
            json.loads('{"if": {}, "if": {}}', object_pairs_hook=reject_duplicate_keys)

    def test_pending_record_without_attestation_is_accepted(self) -> None:
        self.assert_valid(pending_record())

    def test_approved_record_with_attestation_is_accepted(self) -> None:
        self.assert_valid(approved_record())

    def test_approved_record_without_attester_is_rejected(self) -> None:
        record = approved_record()
        del record["attester"]
        self.assert_invalid(record, "missing required property attester")

    def test_approved_record_without_attestation_date_is_rejected(self) -> None:
        record = approved_record()
        del record["attestation_date"]
        self.assert_invalid(record, "missing required property attestation_date")

    def test_passed_technical_status_with_verified_gaps_is_accepted(self) -> None:
        record = pending_record()
        record["technical_status"] = "passed"
        self.assert_valid(record)

    def test_unknown_formal_status_is_rejected(self) -> None:
        record = pending_record()
        record["formal_status"] = "certified"
        self.assert_invalid(record, "allowed enum")

    def test_verified_count_and_gaps_must_fit_total_mandatory_items(self) -> None:
        record = pending_record()
        record["verified_item_count"] = 24
        self.assert_invalid(record, "exceeds total_mandatory_items")

    def test_rejected_branch_requires_attester_and_rejection_reason(self) -> None:
        record = pending_record()
        record["formal_status"] = "rejected"
        record["attester"] = "synthetic-reviewer@example.invalid"
        record["blocked_reasons"] = ["Synthetic rejection fixture."]
        self.assert_valid(record)

        missing_attester = copy.deepcopy(record)
        del missing_attester["attester"]
        self.assert_invalid(missing_attester, "missing required property attester")

        empty_reasons = copy.deepcopy(record)
        empty_reasons["blocked_reasons"] = []
        self.assert_invalid(empty_reasons, "fewer than 1 items")

    def test_repository_qualification_record_validates(self) -> None:
        record = json.loads(
            RECORD_PATH.read_text(encoding="utf-8"),
            object_pairs_hook=reject_duplicate_keys,
        )
        self.assert_valid(record)


if __name__ == "__main__":
    unittest.main(verbosity=2)
