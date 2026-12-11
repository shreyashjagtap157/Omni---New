# INST-002: Installer Code Signing — Required Evidence

## Status: Blocked

## Blocker

Installer code signing requires a genuine trusted production Authenticode publisher identity and successful clean-Windows trust verification. Production code signing certificates required per owner authorization G.

## What Is Required

To move INST-002 from Blocked to Verified, the following must be demonstrated:

1. **Production-trusted code signing certificate**: A genuine Authenticode code signing certificate from a trusted Certificate Authority (e.g., DigiCert, Sectigo, GlobalSign), provisioned by the project owner. This cannot be self-attested or self-signed.

2. **Real release artifact signing**: Actual Omni release artifacts (installer, driver binary, runtime DLLs) must be signed with the production certificate and pass publisher/chain/trust verification on clean Windows.

3. **Clean-Windows trust verification**: Signed artifacts must verify as trusted on a clean Windows installation (non-admin account), with certificate chain validation succeeding.

## What Was Already Verified (Test-Only)

The following was verified with an ephemeral self-signed test certificate:
- `Invoke-FileSigning()`: cert discovery, file signing, tampered-file rejection, missing/invalid cert handling — all verified
- `tools/omni-installer/installer-qualify.ps1`: per-user install, paths with spaces, upgrade, repair, uninstall, reinstall, driver --help, driver --run

**Important:** These test-certificate results do NOT qualify INST-002. Per the charter, production trust cannot be fabricated or self-attested without the actual authority. A self-signed certificate is explicitly not a substitute for a production-trusted publisher identity.

## External Dependency

This requires:
- A production code signing certificate provisioned by the project owner (owner authorization G)
- Access to a clean Windows environment for trust verification
- Private key handling must follow security policy — never store private keys in Git, logs, or artifacts

## Why I Can't Resolve This

- I cannot create or obtain a production-trusted Authenticode certificate
- I cannot act as a Certificate Authority
- I must not fabricate self-signed substitutes and present them as production-trusted
- I must not handle private keys

## Acceptance Criteria

- [ ] Project owner provisions a genuine production code signing certificate
- [ ] Release artifacts signed with production certificate
- [ ] Signed artifacts pass publisher/chain/trust verification on clean Windows
- [ ] INST-002 status updated from Blocked to Verified in `IMPLEMENTATION_INVENTORY.md`

## Related Documents

- `tools/omni-installer/INSTALLER_QUALIFICATION.md`
- `tools/omni-installer/installer-qualify.ps1`
- `IMPLEMENTATION_INVENTORY.md` (INST-002 entry)
