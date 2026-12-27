## What and why

<!-- One or two sentences. Link the issue if there is one. -->

## Checks

- [ ] `pnpm lint`, `pnpm typecheck`, `pnpm test` and `pnpm build` pass
- [ ] `cargo fmt --check`, `cargo clippy -D warnings` and `cargo test` pass (if Rust changed)
- [ ] `pnpm check:ipc` passes (if an IPC type changed, I ran `pnpm generate:ipc`)
- [ ] `pnpm e2e` passes (if a surface changed), and I added or updated tests
- [ ] No secrets, and nothing private (titles, addresses, tokens, paths) in code, tests, logs or screenshots
- [ ] No real network access in tests
- [ ] `docs/CODEMAP.md` and `CHANGELOG.md` updated if needed

## AI assistance

<!-- If an AI tool wrote a substantial part of this change, name it and say what you checked yourself. Otherwise write "none". -->
