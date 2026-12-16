#!/usr/bin/env python3
"""Named checks that installer qualification documentation matches repository artifacts."""

from __future__ import annotations

import re
import tomllib
import unittest
from pathlib import Path, PureWindowsPath

ROOT = Path(__file__).resolve().parents[2]
QUALIFICATION_DOC = ROOT / "tools" / "omni-installer" / "INSTALLER_QUALIFICATION.md"
QUALIFICATION_SCRIPT = ROOT / "tools" / "omni-installer" / "installer-qualify.ps1"
WORKSPACE_MANIFEST = ROOT / "Cargo.toml"
CI_WORKFLOW = ROOT / ".github" / "workflows" / "ci.yml"
QUALIFICATION_JOB_NAME = "Qualify Windows installer payload"

# Each documented scenario must have concrete counterparts in the executable
# qualification script. These are repository-structure checks only; they do
# not run the installer or make any installation, signing, or trust claim.
SCENARIO_REQUIREMENTS = (
    (
        "Locked release build",
        ("--workspace", "--locked", "--release", "Required $Configuration product binaries are present"),
    ),
    ("Per-user install without elevation", ("-Scope PerUser",)),
    ("Preservation of all prior PATH entries", ("Test-PathPreservation",)),
    ("Install manifest coverage", ("Install manifest covers every specification file",)),
    (
        "runtime DLL, C ABI header and import library",
        ("bin\\omni_runtime_ffi.dll", "sdk\\include\\omni-rt.h", "sdk\\lib\\omni-rt.lib"),
    ),
    (
        "CycloneDX 1.5 SBOM",
        ("CycloneDX", "1.5", "CycloneDX SBOM binds installed payload hashes"),
    ),
    (
        "omni-driver --help",
        ("--help", "--run", "$fmt $source", "--check", "--native", "provenance.json"),
    ),
    ("External C programs", ("Test-InstalledCApi",)),
    ("Repair", ("-Mode Repair",)),
    (
        "Upgrade, uninstall, reinstallation and a path containing spaces",
        ("-Mode Upgrade", "-Mode Uninstall", "Omni Test Install"),
    ),
    (
        "Cleanup and restoration",
        ('SetEnvironmentVariable("PATH"', 'SetEnvironmentVariable("OMNI_SPEC_ROOT"'),
    ),
)

PATH_LITERAL_RE = re.compile(r"`([^`\n]*[/\\][^`\n]+)`")
DOCUMENTED_EXECUTABLE_RE = re.compile(r"`(omni-[a-z0-9-]+)(?:\.exe)?(?:\s+[^`]*)?`")
SCRIPT_PAYLOAD_EXECUTABLE_RE = re.compile(r'"([^"\n]+\.exe)"')


class InstallerQualificationDocumentTests(unittest.TestCase):
    def documentation(self) -> str:
        if not QUALIFICATION_DOC.is_file():
            self.fail(f"Installer qualification documentation is missing at {QUALIFICATION_DOC}.")
        text = QUALIFICATION_DOC.read_text(encoding="utf-8")
        if not text.strip():
            self.fail("Installer qualification documentation is empty.")
        return text

    def qualification_script(self) -> str:
        if not QUALIFICATION_SCRIPT.is_file():
            self.fail(f"Installer qualification script is missing at {QUALIFICATION_SCRIPT}.")
        return QUALIFICATION_SCRIPT.read_text(encoding="utf-8")

    def workspace_executable_names(self) -> set[str]:
        if not WORKSPACE_MANIFEST.is_file():
            self.fail(f"Workspace manifest is missing at {WORKSPACE_MANIFEST}.")
        with WORKSPACE_MANIFEST.open("rb") as manifest_file:
            workspace = tomllib.load(manifest_file)

        members = workspace.get("workspace", {}).get("members", [])
        if not members:
            self.fail("Cargo.toml does not declare any workspace members.")

        executable_names: set[str] = set()
        for member in members:
            member_path = (ROOT / member).resolve()
            try:
                member_path.relative_to(ROOT.resolve())
            except ValueError:
                self.fail(f"Workspace member '{member}' resolves outside the repository.")
            manifest_path = member_path / "Cargo.toml"
            if not manifest_path.is_file():
                self.fail(f"Workspace member '{member}' has no Cargo.toml.")
            with manifest_path.open("rb") as member_file:
                package = tomllib.load(member_file)
            package_name = package.get("package", {}).get("name")
            if not package_name:
                self.fail(f"Workspace member '{member}' has no package name.")
            executable_names.add(package_name)
            for binary in package.get("bin", []):
                binary_name = binary.get("name")
                if binary_name:
                    executable_names.add(binary_name)
        return executable_names

    def test_named_paths_and_workflow_job_exist(self) -> None:
        documentation = self.documentation()
        paths = sorted(set(PATH_LITERAL_RE.findall(documentation)))
        if not paths:
            self.fail("Installer qualification documentation names no repository path to validate.")

        for raw_path in paths:
            normalized = raw_path.replace("\\", "/")
            candidate = (ROOT / normalized).resolve()
            try:
                candidate.relative_to(ROOT.resolve())
            except ValueError:
                self.fail(f"Installer qualification documentation path '{raw_path}' escapes the repository.")
            if not candidate.exists():
                self.fail(
                    f"Installer qualification documentation names missing repository path '{raw_path}'."
                )

        if not CI_WORKFLOW.is_file():
            self.fail(f"CI workflow is missing at {CI_WORKFLOW}.")
        workflow = CI_WORKFLOW.read_text(encoding="utf-8")
        if QUALIFICATION_JOB_NAME not in workflow:
            self.fail(
                "Installer qualification documentation names missing workflow job "
                f"'{QUALIFICATION_JOB_NAME}'."
            )

    def test_documented_payload_executables_are_workspace_members(self) -> None:
        documentation = self.documentation()
        script = self.qualification_script()
        executable_names = self.workspace_executable_names()

        documented = sorted(set(DOCUMENTED_EXECUTABLE_RE.findall(documentation)))
        if not documented:
            self.fail("Installer qualification documentation names no payload executable to validate.")

        # The script names payload files with Windows separators such as
        # "bin\omni-canon.exe". PureWindowsPath splits them on every platform,
        # so this check yields the same result on Linux and on Windows.
        payload_executables = {
            PureWindowsPath(name).stem for name in SCRIPT_PAYLOAD_EXECUTABLE_RE.findall(script)
        }
        if not payload_executables:
            self.fail("Installer qualification script lists no payload executable to validate.")

        for executable in documented:
            if executable not in executable_names:
                self.fail(
                    f"Documented payload executable '{executable}' does not correspond to a "
                    "Cargo package or binary in the workspace."
                )
            if executable not in payload_executables:
                self.fail(
                    f"Documented payload executable '{executable}' is not present in the "
                    "installer qualification script's executable payload."
                )

        for executable in sorted(payload_executables):
            if executable not in executable_names:
                self.fail(
                    f"Installer payload executable '{executable}' does not correspond to a "
                    "Cargo package or binary in the workspace."
                )

    def test_documented_qualification_steps_exist_in_script(self) -> None:
        documentation = self.documentation()
        script = self.qualification_script()

        scenario_match = re.search(
            r"^## Automated scenarios\s*$\n(?P<body>.*?)(?=^## |\Z)",
            documentation,
            re.MULTILINE | re.DOTALL,
        )
        if scenario_match is None:
            self.fail("Installer qualification documentation has no 'Automated scenarios' section.")
        bullets = [
            line[2:].strip()
            for line in scenario_match.group("body").splitlines()
            if line.startswith("- ")
        ]
        if not bullets:
            self.fail("Installer qualification documentation lists no automated scenarios.")

        if len(bullets) != len(SCENARIO_REQUIREMENTS):
            self.fail(
                "Installer qualification documentation scenario count changed: "
                f"documented={len(bullets)}, mapped={len(SCENARIO_REQUIREMENTS)}."
            )

        for bullet in bullets:
            matches = [
                (doc_fragment, script_fragments)
                for doc_fragment, script_fragments in SCENARIO_REQUIREMENTS
                if doc_fragment.casefold() in bullet.casefold()
            ]
            if len(matches) != 1:
                self.fail(
                    "Installer qualification documentation scenario has no unique executable "
                    f"counterpart mapping: '{bullet}'."
                )

        for doc_fragment, script_fragments in SCENARIO_REQUIREMENTS:
            if not any(doc_fragment.casefold() in bullet.casefold() for bullet in bullets):
                self.fail(
                    "Installer qualification documentation is missing mapped scenario "
                    f"'{doc_fragment}'."
                )
            for script_fragment in script_fragments:
                if script_fragment not in script:
                    self.fail(
                        f"Documented installer scenario '{doc_fragment}' has no executable "
                        f"counterpart '{script_fragment}' in installer-qualify.ps1."
                    )

        if script.count("Invoke-Installer -Mode Install") < 2:
            self.fail(
                "Documented installer scenario 'Upgrade, uninstall, reinstallation and a path "
                "containing spaces' requires a second install, but installer-qualify.ps1 "
                "contains fewer than two install invocations."
            )


if __name__ == "__main__":
    unittest.main(verbosity=2)
