# Security policy

## Reporting a vulnerability

Please do not open a public issue for a security problem. Use GitHub's private reporting instead:
open the **Security** tab of [ozanggnr/orbit-os](https://github.com/ozanggnr/orbit-os/security), choose
**Report a vulnerability**, and describe what you found and how to reproduce it. If that button is not available,
open a normal issue that says only "security contact requested" and no details; a maintainer will reply there with a
private channel.

You can expect a first answer within 7 days. Fixes for confirmed problems ship in the next release, and the
changelog names the fix once users have had time to update.

## Supported versions

Only the latest release gets fixes. Orbit OS updates itself on request (Settings > Check now), so the latest
release is the one to run.

## What is in scope

- The installer and uninstaller, the updater (signature check, host pinning, downgrade refusal), the sign-in entry
  and `--cleanup` mode.
- The IPC boundary between the window and the Rust core (`src-tauri/capabilities`, `src-tauri/src/ipc`).
- Storage of secrets (Windows Credential Manager), the Google OAuth loopback flow, and anything that reads files.

## How releases are protected

- Each release has a SHA-256 checksum file, and the update manifest is verified with a minisign key whose public half
  is in `src-tauri/tauri.conf.json`. The private half is kept outside the repository and in CI secrets only.
- A leaked or lost updater key is handled as described in `docs/RELEASING.md` ("If the signing key is lost or
  leaked").
- Dependencies are checked with `cargo audit`, `cargo deny` and `pnpm audit` before every release.

See also `docs/review/security-review-1.md`.
