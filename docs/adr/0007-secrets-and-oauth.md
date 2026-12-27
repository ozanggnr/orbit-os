# ADR-0007: OS keychain, PKCE loopback OAuth, calendar first

**Date**: 2026-12-15
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §0, D7

## Context

A distributed desktop binary cannot hold a client secret. Google treats Gmail read as a restricted scope, which to our knowledge needs a yearly third-party assessment.

## Decision

Secrets live in the OS keychain behind the `SecretStore` trait. OAuth runs in the system browser with PKCE and a loopback redirect. API keys are supplied by the user. Google Calendar and Tasks ship first; mail is M12 and Microsoft 365 is M13.

## Alternatives considered

- Encrypted secrets in SQLite: rejected because the key would sit next to the data.
- A hosted token broker: rejected because it adds a server and an operator with access to user tokens.

## Consequences

- No secret reaches the repo, SQLite, logs or the frontend.
- The keychain adapter arrives in M9. Until then only the trait and a test implementation exist.
- Scope tiers must be checked against current Google docs at M9 and M12.
