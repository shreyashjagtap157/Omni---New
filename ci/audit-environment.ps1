#!/usr/bin/env pwsh
# Report and fail-closed check the facts needed to interpret later CI evidence.
$ErrorActionPreference = "Stop"

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Definition
$workspaceRoot = (Resolve-Path (Join-Path $scriptDir "..")).Path
$toolchainFile = Join-Path $workspaceRoot "rust-toolchain.toml"
$assertScript = Join-Path $scriptDir "assert-toolchain.ps1"

function Fail([string] $message) {
    Write-Host "[-] FAIL-CLOSED: $message" -ForegroundColor Red
    exit 101
}

Write-Host "=== [Omni CI] Environment Audit (Windows) ==="

if (!(Test-Path $toolchainFile -PathType Leaf)) {
    Fail "Toolchain definition file missing at $toolchainFile"
}

$toolchainContent = Get-Content $toolchainFile -Raw
if ($toolchainContent -match 'channel\s*=\s*"([^"]+)"') {
    $expectedChannel = $matches[1]
} else {
    Fail "Failed to parse 'channel' from $toolchainFile"
}
Write-Host "[+] Pinned toolchain channel: $expectedChannel"

foreach ($bin in @("rustup", "rustc", "cargo", "git", "pwsh")) {
    if (!(Get-Command $bin -ErrorAction SilentlyContinue)) {
        Fail "Required binary '$bin' not found in PATH."
    }
}

# Use the repository's existing gate as the single toolchain standard. A child
# process preserves its fail-closed exit status without terminating this audit.
Write-Host "[+] Command: pwsh -NoProfile -File ci/assert-toolchain.ps1"
& (Get-Command pwsh).Source -NoProfile -File $assertScript
$assertExitCode = $LASTEXITCODE
if ($assertExitCode -ne 0) {
    Fail "ci/assert-toolchain.ps1 rejected the active toolchain (exit $assertExitCode)."
}

Write-Host "[+] Command: rustup show active-toolchain"
$activeToolchain = ((& rustup show active-toolchain | Select-Object -First 1) | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($activeToolchain)) {
    Fail "rustup did not report an active toolchain."
}
$activeToolchainName = ($activeToolchain -split " ")[0]
Write-Host "[+] Active toolchain: $activeToolchainName"

Write-Host "[+] Command: rustc --version"
$rustcVersion = ((& rustc --version) | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($rustcVersion)) {
    Fail "rustc did not report its version."
}
Write-Host "[+] rustc version: $rustcVersion"
if (!$rustcVersion.Contains(" $expectedChannel ")) {
    Fail "Active rustc ($rustcVersion) does not match pinned channel ($expectedChannel)."
}

Write-Host "[+] Command: [System.Runtime.InteropServices.RuntimeInformation]::OSDescription"
$hostOS = [System.Runtime.InteropServices.RuntimeInformation]::OSDescription
if ([string]::IsNullOrWhiteSpace($hostOS)) { Fail "Unable to determine the host operating system." }
Write-Host "[+] Host operating system: $hostOS"

Write-Host "[+] Command: [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture"
$hostArchitecture = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
if ([string]::IsNullOrWhiteSpace($hostArchitecture)) { Fail "Unable to determine the host architecture." }
Write-Host "[+] Host architecture: $hostArchitecture"

Write-Host "[+] Command: cargo metadata --no-deps --format-version 1"
$metadataText = ((& cargo metadata --no-deps --format-version 1) | Out-String)
if ($LASTEXITCODE -ne 0) { Fail "cargo metadata failed." }
try {
    $metadata = $metadataText | ConvertFrom-Json
} catch {
    Fail "Unable to parse cargo metadata: $($_.Exception.Message)"
}
$memberCount = @($metadata.packages).Count
if ($memberCount -lt 1) { Fail "Invalid workspace member count: $memberCount" }
Write-Host "[+] Workspace member count: $memberCount"

Write-Host "[+] Command: cargo --version"
$cargoVersion = ((& cargo --version) | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($cargoVersion)) {
    Fail "cargo did not report its version."
}
Write-Host "[+] cargo version: $cargoVersion"

Write-Host "[+] Command: git rev-parse HEAD"
$commitIdentity = ((& git -C $workspaceRoot rev-parse HEAD) | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $commitIdentity -notmatch '^[0-9a-f]{40}$') {
    Fail "Invalid commit identity: '$commitIdentity'."
}
Write-Host "[+] Commit identity: $commitIdentity"

Write-Host "[+] PASS: Environment facts recorded for commit $commitIdentity."
exit 0
