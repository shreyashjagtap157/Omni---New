#!/usr/bin/env bash
# Report and fail-closed check the facts needed to interpret later CI evidence.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WORKSPACE_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
TOOLCHAIN_FILE="${WORKSPACE_ROOT}/rust-toolchain.toml"

fail() {
    echo "[-] FAIL-CLOSED: $*" >&2
    exit 101
}

metadata_member_count() {
    local code='import json, sys; print(len(json.load(sys.stdin)["packages"]))'
    if command -v python3 >/dev/null 2>&1; then
        python3 -c "${code}"
    elif command -v py >/dev/null 2>&1; then
        py -3 -c "${code}"
    elif command -v python >/dev/null 2>&1; then
        python -c "${code}"
    else
        echo "No Python interpreter is available to parse cargo metadata." >&2
        return 1
    fi
}

echo "=== [Omni CI] Environment Audit ==="

[[ -f "${TOOLCHAIN_FILE}" ]] || fail "Toolchain definition file missing at ${TOOLCHAIN_FILE}"
EXPECTED_CHANNEL="$(awk -F'"' '/^[[:space:]]*channel[[:space:]]*=/ {print $2}' "${TOOLCHAIN_FILE}" | tr -d '\r')"
[[ -n "${EXPECTED_CHANNEL}" ]] || fail "Failed to parse 'channel' from ${TOOLCHAIN_FILE}"
echo "[+] Pinned toolchain channel: ${EXPECTED_CHANNEL}"

for bin in rustup rustc cargo git uname; do
    command -v "${bin}" >/dev/null 2>&1 || fail "Required binary '${bin}' not found in PATH."
done

# Use the repository's existing gate as the single toolchain standard. Running it
# as a child process preserves its fail-closed exit status and output.
echo "[+] Command: bash ci/assert-toolchain.sh"
if ! bash "${SCRIPT_DIR}/assert-toolchain.sh"; then
    fail "ci/assert-toolchain.sh rejected the active toolchain."
fi

echo "[+] Command: rustup show active-toolchain"
ACTIVE_TOOLCHAIN="$(rustup show active-toolchain | tr -d '\r' | awk '{print $1}')"
[[ -n "${ACTIVE_TOOLCHAIN}" ]] || fail "rustup did not report an active toolchain."
echo "[+] Active toolchain: ${ACTIVE_TOOLCHAIN}"

echo "[+] Command: rustc --version"
RUSTC_VERSION="$(rustc --version | tr -d '\r')"
[[ -n "${RUSTC_VERSION}" ]] || fail "rustc did not report its version."
echo "[+] rustc version: ${RUSTC_VERSION}"
grep -F -q " ${EXPECTED_CHANNEL} " <<<" ${RUSTC_VERSION} " || fail "Active rustc (${RUSTC_VERSION}) does not match pinned channel (${EXPECTED_CHANNEL})."

echo "[+] Command: uname -s"
HOST_OS="$(uname -s | tr -d '\r')"
[[ -n "${HOST_OS}" ]] || fail "Unable to determine the host operating system."
echo "[+] Host operating system: ${HOST_OS}"

echo "[+] Command: uname -m"
HOST_ARCHITECTURE="$(uname -m | tr -d '\r')"
[[ -n "${HOST_ARCHITECTURE}" ]] || fail "Unable to determine the host architecture."
echo "[+] Host architecture: ${HOST_ARCHITECTURE}"

echo "[+] Command: cargo metadata --no-deps --format-version 1"
METADATA="$(cargo metadata --no-deps --format-version 1)" || fail "cargo metadata failed."
MEMBER_COUNT="$(printf '%s' "${METADATA}" | metadata_member_count)" || fail "Unable to parse cargo metadata."
[[ "${MEMBER_COUNT}" =~ ^[1-9][0-9]*$ ]] || fail "Invalid workspace member count: '${MEMBER_COUNT}'."
echo "[+] Workspace member count: ${MEMBER_COUNT}"

echo "[+] Command: cargo --version"
CARGO_VERSION="$(cargo --version | tr -d '\r')"
[[ -n "${CARGO_VERSION}" ]] || fail "cargo did not report its version."
echo "[+] cargo version: ${CARGO_VERSION}"

echo "[+] Command: git rev-parse HEAD"
COMMIT_IDENTITY="$(git -C "${WORKSPACE_ROOT}" rev-parse HEAD | tr -d '\r')" || fail "git rev-parse HEAD failed."
[[ "${COMMIT_IDENTITY}" =~ ^[0-9a-f]{40}$ ]] || fail "Invalid commit identity: '${COMMIT_IDENTITY}'."
echo "[+] Commit identity: ${COMMIT_IDENTITY}"

echo "[+] PASS: Environment facts recorded for commit ${COMMIT_IDENTITY}."
exit 0
