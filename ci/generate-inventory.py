#!/usr/bin/env python3
"""Render the generated sections of IMPLEMENTATION_INVENTORY.md from ci/inventory.json.

The generator is deterministic: no timestamps, stable ordering, LF line endings, and
explicit begin/end markers.  Non-generated prose outside the markers is preserved.
"""

from __future__ import annotations

import argparse
import json
import sys
from collections import Counter
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_JSON = ROOT / "ci" / "inventory.json"
DEFAULT_MARKDOWN = ROOT / "IMPLEMENTATION_INVENTORY.md"
BEGIN_MARKER = "<!-- BEGIN GENERATED INVENTORY: DO NOT EDIT -->"
END_MARKER = "<!-- END GENERATED INVENTORY: DO NOT EDIT -->"
STATUS_ORDER = ("Verified", "Partial", "Accepted", "Blocked", "Approved-for-Deferral")
EXCLUSION_STATUS = {
    "COMP-017": "N/A (duplicate of COMP-011; not a separate mandatory requirement)",
    "COMP-018": "N/A (identifier does not exist)",
}


def load_inventory(path: Path) -> dict[str, Any]:
    with path.open("r", encoding="utf-8") as handle:
        data = json.load(handle)
    if not isinstance(data, dict):
        raise ValueError(f"{path} must contain a JSON object")
    return data


def _cell(value: object) -> str:
    text = "" if value is None else str(value)
    return text.replace("|", "\\|").replace("\r\n", "\n").replace("\r", "\n").replace("\n", "<br>")


def _list_cell(values: object) -> str:
    if not isinstance(values, list):
        return _cell(values)
    return "<br>".join(_cell(value) for value in values) if values else "—"


def _summary(data: dict[str, Any]) -> str:
    mandatory = data.get("mandatory", [])
    counts = Counter(item.get("status") for item in mandatory)
    lines = [
        "## Summary",
        "",
        "| Category | Count | Items |",
        "|---|---:|---|",
    ]
    for status in STATUS_ORDER:
        ids = sorted(item["id"] for item in mandatory if item.get("status") == status)
        listing = ", ".join(ids) if ids else "—"
        lines.append(f"| {status} | {counts.get(status, 0)} | {_cell(listing)} |")
    lines.append(f"| **Total** | **{len(mandatory)}** | Mandatory items |")
    return "\n".join(lines)


def _detail_section(status: str, items: list[dict[str, Any]]) -> str:
    ordered = sorted(items, key=lambda item: item["id"])
    lines = [
        f"## {status} Items ({len(ordered)})",
        "",
        "| ID | Item | Scope | Summary | Acceptance | Source | Test | Command | Result | Commit | CI Run | Status |",
        "|---|---|---|---|---|---|---|---|---|---|---|---|",
    ]
    for item in ordered:
        evidence = item.get("evidence", {})
        lines.append(
            "| "
            + " | ".join(
                [
                    _cell(item.get("id", "")),
                    _cell(item.get("id", "")),
                    _cell(item.get("scope_class", "")),
                    _cell(item.get("summary", "")),
                    _cell(item.get("acceptance", "")),
                    _list_cell(evidence.get("source", [])),
                    _list_cell(evidence.get("test", [])),
                    _cell(evidence.get("command", "")),
                    _cell(evidence.get("result", "")),
                    _cell(evidence.get("commit", "")),
                    _cell(evidence.get("ci_run", "")),
                    _cell(item.get("status", "")),
                ]
            )
            + " |"
        )
    return "\n".join(lines)


def _excluded_section(data: dict[str, Any]) -> str:
    excluded = sorted(data.get("excluded", []), key=lambda item: item["id"])
    lines = [
        f"## Excluded Identifiers ({len(excluded)})",
        "",
        "| ID | Reason |",
        "|---|---|",
    ]
    for item in excluded:
        lines.append(f"| {_cell(item.get('id', ''))} | {_cell(item.get('reason', ''))} |")
    return "\n".join(lines)


def _status_summary(data: dict[str, Any]) -> str:
    mandatory = sorted(data.get("mandatory", []), key=lambda item: item["id"])
    excluded = sorted(data.get("excluded", []), key=lambda item: item["id"])
    lines = [
        "## Requirement Identifier Status Summary",
        "",
        "| ID | Status |",
        "|---|---|",
    ]
    for item in mandatory:
        lines.append(f"| {_cell(item.get('id', ''))} | {_cell(item.get('status', ''))} |")
    for item in excluded:
        item_id = item.get("id", "")
        lines.append(f"| {_cell(item_id)} | {_cell(EXCLUSION_STATUS.get(item_id, 'N/A'))} |")
    return "\n".join(lines)


def render_generated(data: dict[str, Any]) -> str:
    mandatory = data.get("mandatory", [])
    blocks = [_summary(data)]
    for status in STATUS_ORDER:
        blocks.append(_detail_section(status, [item for item in mandatory if item.get("status") == status]))
    blocks.append(_excluded_section(data))
    blocks.append(_status_summary(data))
    return "\n\n".join(blocks)


def render_markdown(existing: str, data: dict[str, Any]) -> str:
    normalized = existing.replace("\r\n", "\n").replace("\r", "\n")
    if normalized.count(BEGIN_MARKER) != 1 or normalized.count(END_MARKER) != 1:
        raise ValueError("inventory must contain exactly one generated begin marker and one end marker")
    begin = normalized.index(BEGIN_MARKER)
    end = normalized.index(END_MARKER)
    if end <= begin:
        raise ValueError("inventory generated end marker must follow the begin marker")
    prefix = normalized[:begin]
    suffix = normalized[end + len(END_MARKER):]
    generated = BEGIN_MARKER + "\n\n" + render_generated(data) + "\n\n" + END_MARKER
    return prefix + generated + suffix


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--json", dest="json_path", type=Path, default=DEFAULT_JSON)
    parser.add_argument("--markdown", dest="markdown_path", type=Path, default=DEFAULT_MARKDOWN)
    parser.add_argument("--check", action="store_true", help="Fail if the Markdown is not byte-identical to generated output")
    args = parser.parse_args()

    try:
        data = load_inventory(args.json_path)
        existing = args.markdown_path.read_text(encoding="utf-8")
        rendered = render_markdown(existing, data)
    except (OSError, ValueError, json.JSONDecodeError) as error:
        print(f"inventory generation failed: {error}", file=sys.stderr)
        return 1

    payload = rendered.encode("utf-8")
    current = args.markdown_path.read_bytes()
    if args.check:
        if current != payload:
            print(f"inventory Markdown is not in sync with {args.json_path}", file=sys.stderr)
            return 1
        print(f"inventory Markdown is in sync with {args.json_path}")
        return 0

    args.markdown_path.write_bytes(payload)
    print(f"wrote {args.markdown_path} from {args.json_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
