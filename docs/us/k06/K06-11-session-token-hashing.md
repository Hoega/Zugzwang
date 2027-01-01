# K06-11: Hash session tokens in the database

Status: to do. Depends on: none. **Must be live in production before K06-08** (the rehearsal dump). Not a k3s change: it is a prerequisite that makes every dump and backup safer. Decisions: makes D8 moot. Refs: `backend/src/auth.rs`, `backend/migrations/003_users_and_sessions.sql`, K06-06 ("dumps are sensitive").

## Story
**As** a Zugzwang user,
**I want** the database to hold only a hash of my session token,
**so that** a leaked dump, backup or off-host copy cannot be used to sign in as me.

## Current state
`sessions.token` holds the raw token (32 random bytes, URL-safe base64), the same value as the `session` cookie. Anyone with a dump can set that cookie and be signed in for up to 30 days. Every K06 dump (migration, daily backups, off-host copies) would carry them.

## Rules
- **Store `token_hash`**, the lowercase hex SHA-256 of the token string. A fast hash is enough: the token has 256 bits of entropy, so no salt and no slow KDF (unlike passwords).
- **Migration `005_session_token_hash.sql`**, in one transaction:
  - add `token_hash TEXT`;
  - backfill `encode(sha256(convert_to(token, 'UTF8')), 'hex')` (`sha256()` is built into Postgres 11 and later, so no extension is needed);
  - `SET NOT NULL`, a unique index on `token_hash`, then drop `token` and `idx_sessions_token`.
  
  **Existing sessions keep working**: the cookie value does not change, and the server hashes what it receives. Nobody is signed out.
- **Code**: `create_session` returns the raw token for the cookie and inserts its hash. `validate_session` and `delete_session` hash the cookie value and look up by `token_hash`. One helper, `hash_token(&str) -> String`, using the `sha2` crate (new dependency, RustSec-clean) and `hex` or a manual encoder.
- **Never log** the raw token or its hash.
- **Rollback**: the migration is one-way (raw tokens cannot be recovered). Rolling back the code after the migration means everyone signs in again, which is acceptable. Written in the commit message and CLAUDE.md.
- **Ships through the current deploy** (`task deploy:vps`, compose), well before the K06 rehearsal, so the migration dump already has no raw token.

## Acceptance criteria
- **Given** a user signed in before the deploy, **then** they are still signed in after it (the backfill works).
- **Given** the deployed migration, **then** `\d sessions` shows no `token` column, and `SELECT count(*) FROM sessions WHERE token_hash !~ '^[0-9a-f]{64}$'` is 0.
- **Given** a dump, **when** a `token_hash` value is set as the `session` cookie, **then** the API answers 401.
- **Given** logout, **then** the session row is deleted (looked up by hash).
- `cargo test`: hashing is deterministic and matches Postgres's `sha256()` for the same input (test vector), create, validate and delete round-trip (with a test database if one exists, or a unit test on the helper plus a test vector checked against Postgres once by hand).

## Tasks
1. Migration 005, `auth.rs` changes, `sha2` dependency, tests.
2. Deploy to production on compose. Check a pre-existing session survives.
3. CLAUDE.md: the schema note (`sessions.token_hash`), "tokens are never stored in clear".
4. Mark D8 moot in [open-decisions.md](open-decisions.md): K06-06 drops `--exclude-table-data=sessions`, and every dump is complete.

## Out of scope
- Session expiry cleanup (expired rows are never deleted today; a small follow-up).
- The cookie's `Secure` flag (K06-12).
