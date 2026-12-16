#!/usr/bin/env pwsh
#===============================================================================
# rc-stabilize.ps1 — Release-Candidate Stabilization
#
# Performs a complete RC cycle:
# 1. Verify git status and source revision
# 2. Build from clean checkout
# 3. Run full verification matrix
# 4. Generate checksums and SBOM
# 5. Run installer qualification
# 6. Store RC artifacts
# 7. Generate stabilization report
#
# Usage: .\rc-stabilize.ps1
#===============================================================================
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$RC_VERSION = "0.2.7-rc.1"
$RC_DIR = Join-Path $env:TEMP "omni-rc-$RC_VERSION-$([guid]::NewGuid().ToString('N'))"
$PASS_COUNT = 0
$FAIL_COUNT = 0
$osDescription = [System.Runtime.InteropServices.RuntimeInformation]::OSDescription
$osArchitecture = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
$platform = "$($osDescription.Trim()) ($osArchitecture)"

function Write-RCStatus {
    param([string] $Step, [string] $Status, [string] $Details = "")
    if ($Status -eq "PASS") {
        Write-Host "[PASS] $Step" -ForegroundColor Green
    } elseif ($Status -eq "WARN") {
        Write-Host "[WARN] $Step" -ForegroundColor Yellow
    } else {
        Write-Host "[FAIL] $Step" -ForegroundColor Red
    }
    if ($Details) { Write-Host "      $Details" -ForegroundColor Gray }
}

function Write-RCHeader {
    param([string] $Text)
    Write-Host ""
    Write-Host "============================================================" -ForegroundColor Cyan
    Write-Host "  $Text" -ForegroundColor Cyan
    Write-Host "============================================================" -ForegroundColor Cyan
}

#-------------------------------------------------------------------------------
# Step 1: Verify git status and source revision
#-------------------------------------------------------------------------------
Write-RCHeader "Step 1: Verify Git Status and Source Revision"

$gitStatus = & git status --short 2>&1
$gitStatusExitCode = $LASTEXITCODE
if ($gitStatusExitCode -ne 0) {
    Write-RCStatus "Git status" "FAIL" "Cannot read git status (exit $gitStatusExitCode)"
    exit 1
}
$workingTreeState = if ($gitStatus) { "not clean" } else { "clean" }
if ($gitStatus) {
    Write-RCStatus "Working tree" "WARN" "Working tree has uncommitted changes (internal RC):"
    $gitStatus | ForEach-Object { Write-Host "      $_" -ForegroundColor Gray }
} else {
    Write-RCStatus "Working tree" "PASS" "clean"
}

$commit = & git rev-parse HEAD 2>&1
$commitExitCode = $LASTEXITCODE
if ($commitExitCode -ne 0) {
    Write-RCStatus "Commit SHA" "FAIL" "Cannot get commit SHA (exit $commitExitCode)"
    exit 1
}
Write-RCStatus "Commit SHA" "PASS" "$commit"

$commitDate = & git log -1 --format=%ci 2>&1
$commitDateExitCode = $LASTEXITCODE
if ($commitDateExitCode -ne 0) {
    Write-RCStatus "Commit date" "FAIL" "Cannot get commit date (exit $commitDateExitCode)"
    exit 1
}
Write-RCStatus "Commit date" "PASS" "$commitDate"

#-------------------------------------------------------------------------------
# Step 2: Build from clean checkout
#-------------------------------------------------------------------------------
Write-RCHeader "Step 2: Build Release Candidate"

$buildResult = & cargo build --workspace --locked --release 2>&1
$buildExitCode = $LASTEXITCODE
if ($buildExitCode -ne 0) {
    Write-RCStatus "Release build" "FAIL" "cargo build --workspace --locked --release failed (exit $buildExitCode)"
    $buildResult | ForEach-Object { Write-Host "      $_" -ForegroundColor Gray }
    exit 1
}
Write-RCStatus "Release build" "PASS" "exit $buildExitCode"

# Verify executables exist
$buildDir = Join-Path (Resolve-Path "target/release") ""
$executables = @(
    "omni-driver.exe",
    "omni-fmt.exe",
    "omni-canon.exe",
    "omni-conform.exe",
    "omni-audit.exe",
    "omni-registry.exe",
    "omni-topology.exe"
)
$missing = @()
foreach ($exe in $executables) {
    $exePath = Join-Path $buildDir $exe
    if (-not (Test-Path $exePath)) {
        $missing += $exe
    }
}
if ($missing.Count -gt 0) {
    Write-RCStatus "Executables present" "FAIL" "Missing: $($missing -join ', ')"
    exit 1
}
Write-RCStatus "Executables present" "PASS" "$($executables.Count) executables"

#-------------------------------------------------------------------------------
# Step 3: Run full verification matrix
#-------------------------------------------------------------------------------
Write-RCHeader "Step 3: Full Verification Matrix"

# cargo fmt
$fmtResult = & cargo fmt --all -- --check 2>&1
$fmtExitCode = $LASTEXITCODE
if ($fmtExitCode -ne 0) {
    Write-RCStatus "cargo fmt" "FAIL" "Formatting check failed (exit $fmtExitCode)"
    $fmtResult | ForEach-Object { Write-Host "      $_" -ForegroundColor Gray }
    exit 1
}
Write-RCStatus "cargo fmt" "PASS" "exit $fmtExitCode"

# cargo clippy
$clippyResult = & cargo clippy --workspace --all-targets --locked -- -D warnings 2>&1
$clippyExitCode = $LASTEXITCODE
if ($clippyExitCode -ne 0) {
    Write-RCStatus "cargo clippy" "FAIL" "Clippy check failed (exit $clippyExitCode)"
    $clippyResult | ForEach-Object { Write-Host "      $_" -ForegroundColor Gray }
    exit 1
}
Write-RCStatus "cargo clippy" "PASS" "exit $clippyExitCode"

# cargo test
$testResult = & cargo test --workspace --locked 2>&1
$testExitCode = $LASTEXITCODE
if ($testExitCode -ne 0) {
    Write-RCStatus "cargo test" "FAIL" "Workspace test suite failed (exit $testExitCode)"
    $testResult | ForEach-Object { Write-Host "      $_" -ForegroundColor Gray }
    exit 1
}
Write-RCStatus "cargo test" "PASS" "exit $testExitCode"

#-------------------------------------------------------------------------------
# Step 4: Generate checksums and SBOM
#-------------------------------------------------------------------------------
Write-RCHeader "Step 4: Checksums and SBOM"

$rcFiles = @()
foreach ($exe in $executables) {
    $exePath = Join-Path $buildDir $exe
    if (Test-Path $exePath) {
        $rcFiles += $exePath
    }
}

$checksums = @{}
foreach ($exePath in $rcFiles) {
    $hash = Get-FileHash -Algorithm SHA256 -Path $exePath
    $checksums[$exePath] = $hash.Hash
    Write-Host "  SHA256 $($hash.Hash)  $exePath" -ForegroundColor Gray
}

$buildDate = (Get-Date).ToString("o")
$sbom = @{
    version       = $RC_VERSION
    commit        = $commit.Trim()
    commitDate    = $commitDate.Trim()
    builtOn       = $buildDate
    scope         = "PerUser"
    files         = @()
    checksums     = @{}
}

foreach ($exePath in $rcFiles) {
    $fileName = Split-Path $exePath -Leaf
    $sbom.files += @($fileName)
    if ($checksums.ContainsKey($exePath)) {
        $sbom.checksums[$fileName] = $checksums[$exePath]
    }
}

# Create RC directory
if (-not (Test-Path $RC_DIR)) {
    New-Item -ItemType Directory -Path $RC_DIR -Force | Out-Null
}

# Copy executables to RC directory
foreach ($exePath in $rcFiles) {
    $dest = Join-Path $RC_DIR (Split-Path $exePath -Leaf)
    Copy-Item $exePath -Destination $dest -Force
}

# Save checksums
$checksumPath = Join-Path $RC_DIR "checksums.sha256"
$checksumContent = @()
foreach ($exePath in $rcFiles) {
    $fileName = Split-Path $exePath -Leaf
    $hash = $checksums[$exePath]
    $checksumContent += "$hash  $fileName"
}
$checksumContent | Set-Content -Path $checksumPath -Encoding UTF8
Write-RCStatus "Checksums" "PASS" "$($rcFiles.Count) files checksummed"

# Save SBOM
$sbomPath = Join-Path $RC_DIR "sbom.json"
$sbom | ConvertTo-Json -Depth 10 | Set-Content -Path $sbomPath -Encoding UTF8
Write-RCStatus "SBOM" "PASS" "SBOM written to $sbomPath"

#-------------------------------------------------------------------------------
# Step 5: Run installer qualification
#-------------------------------------------------------------------------------
Write-RCHeader "Step 5: Windows Installer Qualification"

$installerQualifyPath = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot "installer-qualify.ps1")).Path
$installerQualifyCommand = "pwsh -NoProfile -File `"$installerQualifyPath`""
$qualResult = & pwsh -NoProfile -File $installerQualifyPath 2>&1
$installerQualifyExitCode = $LASTEXITCODE
if ($installerQualifyExitCode -ne 0) {
    Write-RCStatus "Installer qualification" "FAIL" "Installer scenario script failed (exit $installerQualifyExitCode)"
    $qualResult | ForEach-Object { Write-Host "      $_" -ForegroundColor Gray }
    exit 1
}
Write-RCStatus "Installer qualification" "PASS" "exit $installerQualifyExitCode"

#-------------------------------------------------------------------------------
# Step 6: Generate stabilization report
#-------------------------------------------------------------------------------
Write-RCHeader "Step 6: Stabilization Report"

$reportPath = Join-Path $RC_DIR "stabilization-report.md"
$newline = [Environment]::NewLine
$report = @"
# Omni Release-Candidate Stabilization Report

**RC Version:** $RC_VERSION
**Commit:** $commit
**Commit Date:** $commitDate
**Build Date:** $buildDate
**Platform:** $platform
**Working Tree at start:** $workingTreeState

## Verification Results

Each row records one external command executed by this script. The exit status is the value observed immediately after that command.

| Check | Exact command | Exit status | Observed result |
|---|---|---:|---|
| Working-tree status observation | ``git status --short`` | $gitStatusExitCode | Command succeeded; working tree $workingTreeState at start |
| Commit identity | ``git rev-parse HEAD`` | $commitExitCode | Commit SHA: $commit |
| Commit timestamp | ``git log -1 --format=%ci`` | $commitDateExitCode | $commitDate |
| Release workspace build | ``cargo build --workspace --locked --release`` | $buildExitCode | PASS |
| Workspace formatting check | ``cargo fmt --all -- --check`` | $fmtExitCode | PASS |
| Workspace Clippy check | ``cargo clippy --workspace --all-targets --locked -- -D warnings`` | $clippyExitCode | PASS |
| Workspace test suite | ``cargo test --workspace --locked`` | $testExitCode | PASS |
| Windows installer scenario script | ``$installerQualifyCommand`` | $installerQualifyExitCode | PASS |

## Scope Boundary

The workspace test row is the result of the single ``cargo test --workspace --locked`` command shown above. This script does not invoke distinct repository-audit, conformance-suite, codegen-suite, effects-suite, trait-suite, package/build-tool, language-server, or shell-completion checks, so no separate pass rows are asserted for them. No C API compatibility claim is made by this report.

## Generated Artifacts

The release executables were copied to ``$RC_DIR``. SHA-256 values were produced with PowerShell ``Get-FileHash -Algorithm SHA256``. The checksum file and SBOM were written in that same temporary directory. These are generated outputs, not additional verification checks.

"@

foreach ($exePath in $rcFiles) {
    $fileName = Split-Path $exePath -Leaf
    $hash = $checksums[$exePath]
    $report += "- ``$fileName``: ``$hash``$newline"
}

$report += @"

- ``checksums.sha256``
- ``sbom.json``

## Open Release Items

- INST-002: Production-trusted Authenticode signing remains blocked. This run did not supply a production signing identity.
- COMP-020: Linux/macOS verification was not run by this Windows-only script.
- ADR-0002: The formal owner-attested foundation-gate record remains pending. This report does not attest to it.

## Conclusion

On $platform, this run observed commit $commit. The external commands run and their observed exit statuses were:

- ``git status --short`` (exit $gitStatusExitCode)
- ``git rev-parse HEAD`` (exit $commitExitCode)
- ``git log -1 --format=%ci`` (exit $commitDateExitCode)
- ``cargo build --workspace --locked --release`` (exit $buildExitCode)
- ``cargo fmt --all -- --check`` (exit $fmtExitCode)
- ``cargo clippy --workspace --all-targets --locked -- -D warnings`` (exit $clippyExitCode)
- ``cargo test --workspace --locked`` (exit $testExitCode)
- ``$installerQualifyCommand`` (exit $installerQualifyExitCode)

All listed commands exited 0. The working-tree state above is part of the evidence; if it is not clean, the artifacts are not established to reproduce the observed commit. The open release items above remain unresolved. This report records only the checks shown above; it does not establish release eligibility, authorize distribution, or attest to any open item.

"@

$report | Set-Content -Path $reportPath -Encoding UTF8
Write-RCStatus "Stabilization report" "PASS" "$reportPath"

#-------------------------------------------------------------------------------
# Summary
#-------------------------------------------------------------------------------
Write-RCHeader "Release-Candidate Stabilization Complete"

Write-Host ""
Write-Host "RC Version: $RC_VERSION" -ForegroundColor Cyan
Write-Host "Commit: $commit" -ForegroundColor Cyan
Write-Host "RC Directory: $RC_DIR" -ForegroundColor Cyan
Write-Host ""
Write-Host "All recorded external commands exited successfully." -ForegroundColor Green
Write-Host "RC artifacts were written to the temporary directory." -ForegroundColor Cyan
Write-Host ""
Write-Host "Open items that require separate action:"
Write-Host "  1. Obtain production signing credentials for INST-002"
Write-Host "  2. Complete the formal foundation-gate record (ADR-0002)"
Write-Host "  3. Run Linux/macOS verification for COMP-020"
Write-Host ""

exit 0
