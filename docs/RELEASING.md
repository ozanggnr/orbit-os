# Releasing Orbit OS

The owner makes every release. CI builds a **draft** release from a version tag and never publishes it. This page
lists the steps in order, what to check, and what to do when something goes wrong. The design is in
`docs/adr/0033-windows-distribution.md`.

## One-time setup

### 1. The updater signing key

The app only accepts updates signed with one key. The key pair was generated with the Tauri CLI outside the
repository:

| File | Where | Secret? |
| --- | --- | --- |
| `updater.key` | `%USERPROFILE%\.orbit-os-signing\updater.key` | **Yes, private key** |
| `updater-key-password.txt` | `%USERPROFILE%\.orbit-os-signing\updater-key-password.txt` | **Yes, its password** |
| `updater.key.pub` | `%USERPROFILE%\.orbit-os-signing\updater.key.pub` | No. Its content is `plugins.updater.pubkey` in `src-tauri/tauri.conf.json` |

Back the folder up somewhere private (a password manager, or an encrypted drive). Never commit it, paste it into a
chat, or put it in an issue. If you want a new pair: `pnpm tauri signer generate -w <new folder>\updater.key`, then
follow "If the signing key is lost or leaked" below, because every installed copy trusts the old public key.

### 2. GitHub Actions secrets

Repository **Settings > Secrets and variables > Actions > New repository secret**:

| Secret | Value | Needed |
| --- | --- | --- |
| `TAURI_SIGNING_PRIVATE_KEY` | The whole content of `updater.key` (open it in a text editor, copy all) | Yes |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | The content of `updater-key-password.txt` | Yes |
| `ORBIT_WINDOWS_SIGN_COMMAND` | An Authenticode command, see below | No |

Releases hold **no Google client** (ADR-0036): there are no Google secrets to set. Users create their own client
(`docs/GOOGLE-SETUP.md`). Both release jobs run `node scripts/prepare-release.mjs --scan-binary <binary>` after the
build; it fails the release if the binary contains something shaped like a Google client id or secret. A local
release build can be checked the same way: `node scripts/prepare-release.mjs --scan-binary src-tauri/target/release/orbit-os.exe`.
If you had set `ORBIT_GOOGLE_CLIENT_ID` or `ORBIT_GOOGLE_CLIENT_SECRET` as repository secrets before, you can delete them.

### 3. GitHub repository settings

- Enable **private vulnerability reporting** (Settings > Code security) so `SECURITY.md` works.
- Optional: protect the `v*` tags so only you can create them.

## Making a release

1. **Pick the version** (semantic versioning). Change it in all three places, which must agree:
   `package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` (then `cargo check` once so
   `Cargo.lock` follows).
2. **Write the changelog.** In `CHANGELOG.md`, rename the `[Unreleased]` entries into `## [x.y.z] - YYYY-MM-DD`
   (keep an empty `[Unreleased]` above it). The text of this section becomes the release notes and the update
   notes.
3. **Check locally** (optional but quick): `pnpm lint && pnpm typecheck && pnpm test`, `pnpm check:notices`
   (run `pnpm notices` if it fails, then commit the new `THIRD_PARTY_NOTICES.md`), and
   `node scripts/prepare-release.mjs --check-version vX.Y.Z`.
4. **Commit and tag**, then push the tag:
   ```
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```
5. **Wait for the `Release` workflow** (Actions tab). It checks that the tag, the three versions and the changelog
   agree, runs the same gates as CI, `pnpm audit`, `cargo audit` and `cargo deny check`, builds the installer,
   signs the update, writes `SHA256SUMS` and `latest.json`, and creates a **draft** release.
6. **Check the draft** (Releases page, the draft is only visible to you):
   - Assets: `Orbit-OS_X.Y.Z_x64-setup.exe`, `SHA256SUMS`, `latest.json`.
   - `SHA256SUMS` matches `Get-FileHash` of the downloaded installer.
   - `latest.json`: `version` is X.Y.Z, `platforms.windows-x86_64.url` points at this release, `signature` is not empty.
   - The notes are the changelog section (plus a line about SmartScreen when the build is unsigned).
   - Install it on a clean Windows account or machine once (see "Before the first public release").
7. **Publish** the draft. Only now does `https://github.com/ozanggnr/orbit-os/releases/latest/download/latest.json`
   serve the new version, and installed copies find it at their next check.
8. **Verify auto-update from the previous version** (do this every release): install the previous release, open
   Settings, press **Check now**. Expected: "Downloading version X.Y.Z...", then "Version X.Y.Z is ready." and a
   **Restart to update** button. Press it: the installer runs quietly, Orbit OS restarts, Settings shows version
   X.Y.Z, and the autostart setting is unchanged.

## Before the first public release (manual checks)

These need a real machine and cannot run in CI:

1. **Dry run with a pre-release tag** (for example `v0.1.0-rc.1`): put a matching `## [0.1.0-rc.1]` section in the
   changelog and the same version in the three files. Follow the steps above up to "Check the draft", then delete
   the draft and the tag. This proves the secrets and the workflow without publishing anything.
2. **Signed versus unsigned.** Download the installer through a browser (so it carries the mark of the web) and run
   it. Unsigned: SmartScreen shows "Windows protected your PC", **More info** then **Run anyway** works. With a
   certificate: the publisher name shows and the warning is shorter or gone (a new certificate still needs
   reputation, an EV or Azure Artifact Signing certificate gets it faster).
3. **Update N to N+1** with two real releases (step 8 above).
4. **Uninstall with data removal.** Install, open Orbit OS once so it creates its data, close it, then uninstall
   from **Settings > Apps** and tick **Delete the application data**. Afterwards
   `%APPDATA%\app.orbitos.shell` and `%LOCALAPPDATA%\app.orbitos.shell` must be gone. Without the tick they must
   stay. (The automated install test kept the data and removed everything else; this one box was not run against
   a real profile.) Silent form: `uninstall.exe /S /DELETEAPPDATA`.
5. **Autostart box.** Install normally, tick **Start Orbit OS when I sign in** on the last page, start Orbit OS once,
   then check `reg query HKCU\Software\Microsoft\Windows\CurrentVersion\Run` for an `Orbit OS` value with a quoted
   path, and that Settings shows the switch on. Install again silently (`/S`): no entry is added.

## Linux files (M12a, ADR-0034)

The tag also starts the job `release-linux` in `release.yml`. It waits for the Windows job, builds on Ubuntu 22.04, and
adds `Orbit-OS_<version>_amd64.AppImage`, `Orbit-OS_<version>_amd64.deb`, `SHA256SUMS-linux` and a `latest.json` that is the
draft's own manifest plus a `linux-x86_64` entry to the same draft. It needs the same two signing secrets and uses
`--clobber`, so a re-run replaces the files. Only the AppImage is in the update manifest; a `.deb` is updated by hand
and the app says so. Before publishing, download the AppImage on a Linux machine, run it, and check
`docs/design/linux-m12b-checklist.md` step 7.

## Windows code signing (Authenticode)

The pipeline can sign, and signs only when `ORBIT_WINDOWS_SIGN_COMMAND` is set. Without it the installer is
unsigned and the draft says so. The value is a command that Tauri runs for each file, with `%1` replaced by the file
path, for example `signtool sign /fd sha256 /tr http://timestamp.digicert.com /td sha256 /f cert.pfx /p password "%1"`.
The signing happens before the update signature is made, so both stay valid. Nothing below is chosen for you.

| Option | Cost | Trade-offs |
| --- | --- | --- |
| **SignPath Foundation** | Free for qualifying open-source projects | Needs an application and approval; builds must run on a hosted CI (GitHub Actions fits) and be reproducible enough for them to verify the origin; the certificate is theirs, so the publisher name is "SignPath Foundation". Signing goes through their action, so `ORBIT_WINDOWS_SIGN_COMMAND` would be replaced by a workflow step. |
| **Azure Artifact Signing** (formerly Trusted Signing) | Low monthly fee | Needs an Azure account and identity validation; the key never leaves Azure; works in CI with a service principal and the `trusted-signing-cli`. The publisher name is your validated identity. Availability depends on region and entity type. |
| **Paid certificate** (OV or EV from a certificate authority) | Roughly 100 to 600 USD a year | Simple to understand. Since 2023 the private key must be on a hardware token or cloud HSM, which makes unattended CI signing harder (cloud HSM services or a self-hosted runner). EV used to give instant SmartScreen trust; it no longer does, reputation is built by downloads. |

Until you decide, the unsigned installer plus `SHA256SUMS` plus the signed updates is the shipped state.

## Desktop mode recovery (UI-8b, ADR-0039)

If Orbit OS covers the screen and you cannot get out, in this order:

1. Press **Ctrl+Alt+Shift+Q** (exits Orbit and restores the taskbar), or **Ctrl+Alt+Shift+Esc** (safe mode: a normal window, taskbar restored).
2. Right-click the tray icon and choose Quit, or open Orbit's Settings and use **Exit Orbit OS**.
3. Open Task Manager (Ctrl+Shift+Esc), end **Orbit OS**. The taskbar may stay hidden until Orbit starts again: the next start restores it first. To restore it by hand, run `orbit-os.exe --restore-taskbar` from the install folder (no window; exit code 0 means restored). The command only undoes a change Orbit recorded; if the taskbar still hides and you do not want that, turn off Windows Settings > Personalization > Taskbar > Automatically hide the taskbar.
4. Settings > Desktop mode and Settings > Hide the Windows taskbar while Orbit runs turn the behaviour off for good.
5. Uninstalling restores the taskbar and removes the sign-in entry.

`orbit-os.exe --quit` asks a running Orbit to exit cleanly.

## When the advisory gate fails

Both `ci.yml` (push, PR, and weekly schedule) and `release.yml` run `pnpm audit --prod --audit-level high`,
`cargo audit`, and `cargo deny check`. A failure on the weekly schedule means a newly published upstream advisory,
not a product regression. When a new advisory blocks a build or release, inspect which targets actually compile the
affected package (`cargo tree --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc -i <crate>` and
`--target x86_64-unknown-linux-gnu`) and pick one of three paths:

1. **Update:** if a semver-compatible patch exists (`cargo update --manifest-path src-tauri/Cargo.toml -p <crate>`
   or `pnpm up`), apply it, keep lockfile changes minimal, and re-run the full verification suite and `pnpm check:notices`.
2. **Documented ignore:** if no semver-compatible fix exists (for example, it requires a major upstream framework
   upgrade) and the advisory does not meaningfully expose shipped builds (for example, Linux-only local DoS with no
   Windows code and no remote vector), ignore **only that specific advisory ID** in both `src-tauri/.cargo/audit.toml`
   and `src-tauri/deny.toml` with the caller chain, why it does not apply, the condition to remove it, and a review
   date at most 90 days out. Never silence whole warning classes.
3. **Hold the release:** if the advisory affects shipped code over a realistic attack surface and has no workaround,
   wait for a patched dependency or replace the crate before tagging.

## Rollback

- **A bad release, not yet published:** delete the draft and the tag (`git push --delete origin vX.Y.Z`,
  `git tag -d vX.Y.Z`), fix, and tag again.
- **A bad release, already published:** edit the release and mark it **Set as a pre-release** or delete it, so
  `releases/latest` points at the previous good one again. Installed copies never go backwards by themselves (they
  refuse older versions), so publish a **fixed higher version** quickly (X.Y.Z+1). People on the bad version update
  to it.
- **Going back by hand:** download the previous installer from the older release and run it. If the installer
  refuses to install over a newer version, uninstall the newer one first (keep the data).
- **The health trial** stops a version that fails to start twice in a row from being offered again on that
  machine, and shows a notice with a link to the previous release. It does not downgrade by itself (planned as M11b).

## If the signing key is lost or leaked

- **Lost** (no copy, password gone): installed copies cannot be updated any more, because they trust only the old
  public key. Generate a new pair, put the new public key in `tauri.conf.json`, release it, and tell people to
  install that release by hand once. Say so in the release notes.
- **Leaked:** treat it like a stolen password to your users' machines. Delete the secrets in GitHub, publish no
  more updates signed with the old key, generate a new pair, and ship a new installer with the new public key as a
  manual download (an update signed with the old key would be accepted by old copies, so only the old key's holder
  can bridge, and that is the problem). Announce it on the release page and in `SECURITY.md`.

## Before making the repository public

Work through this once, in order. Most items are settings on GitHub, not files.

1. **Decide what the history looks like.** Publish the existing history, or start from one fresh initial commit
   (a new repository or an orphan branch). Check the commit author addresses in `git log --format='%an <%ae>'`
   first: they are public once the repository is. Then run the secret and personal-data scan over the working tree and
   over all refs (patterns: `GOCSPX-`, `AIza`, `ghp_`/`gho_`, `refresh_token` values, private key blocks, home-folder
   paths, email addresses) and fix anything it finds before the first push.
2. **Repository page.** Add a one-line description and topics (for example `tauri`, `rust`, `react`, `launcher`,
   `desktop`, `windows`). Set the website field to the Releases page if you like.
3. **Security.** Turn on **Private vulnerability reporting** (Settings > Code security) so the link in `SECURITY.md`
   and the issue template config works. Turn on Dependabot alerts; `.github/dependabot.yml` is already in the repository.
4. **Branch protection** for the default branch: require a pull request, require the `CI` checks (`verify` and
   `verify-linux`) to pass, require the branch to be up to date, and block force pushes and deletion.
5. **Actions permissions** (Settings > Actions > General): allow GitHub-owned and verified actions only, set the default
   workflow token to read-only (`ci.yml` and `release.yml` already ask for the permissions they need), and require
   approval for workflows from first-time contributors.
6. **Secrets.** Add only `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (Settings > Secrets and
   variables > Actions). `ORBIT_WINDOWS_SIGN_COMMAND` is optional and only needed once you buy a code-signing
   certificate. No Google client belongs in the repository or in a secret: releases contain none (ADR-0036).
7. **First draft release.** Tag a version, let `release.yml` build it as a draft, download the installer, check it
   against `SHA256SUMS`, install it on a clean account, and publish the draft only after that.
8. **Final look.** Open the repository in a private window. Check that the README images load, that no link in the
   README, `docs/` or the issue templates leads to a missing page, and that **Insights > Community standards** is
   green.
