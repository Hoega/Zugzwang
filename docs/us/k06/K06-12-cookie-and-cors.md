# K06-12: Secure session cookie and no open CORS

Status: built and tested locally (2027-01-02, branch `wip/k06-no-cluster`, commit `1162c9a`). **Not deployed**: task 2 (production headers) is the operator's. Depends on: none. Not a k3s change: ship it soon, on compose, independently of K06 (recommended before the cutover, so the migration changes nothing else). Refs: `backend/src/routes/auth.rs` (`set_session_cookie`), `backend/src/main.rs` (`CorsLayer`).

## Story
**As** a Zugzwang user,
**I want** my session cookie never sent over plain HTTP and the API closed to other origins,
**so that** a network attacker or a malicious page cannot take over or abuse my session.

## Current state
- The `session` cookie is `HttpOnly`, `SameSite=Lax`, 30 days, **without `Secure`**. Host nginx redirects HTTP to HTTPS, but the first plain-HTTP request still carries the cookie over the network. The site is HTTPS-only, so the missing flag is a bug today, not a K07 matter.
- `CorsLayer` allows any origin, method and header. Browsers refuse credentialed requests with `Access-Control-Allow-Origin: *`, so cookies are not exposed this way. But the layer serves no purpose: the frontend and the API share one origin in production (host nginx today, the HTTPRoute after K06) and in development (Vite proxies `/api`).

## Rules
- **`Secure` flag** on the session cookie and on the cookie that clears it, controlled by `COOKIE_SECURE` (default `true`). Local development over `http://localhost:5173` works in Chrome and Firefox, which treat localhost as a secure context. If a browser refuses it locally, set `COOKIE_SECURE=false` in `backend/.env` (documented, never in production).
- **Remove the `CorsLayer`** (and the `cors` feature of `tower-http` if nothing else uses it). If a cross-origin client is ever needed, add an explicit origin allowlist then, never `Any`.
- **Check the production headers** after deploy: `Set-Cookie: session=…; HttpOnly; SameSite=Lax; Secure; Path=/; Max-Age=2592000`, and no `Access-Control-Allow-Origin` on any `/api` response.
- **Ships through the current deploy** (compose). The K06 chart sets nothing for it (the default is secure).

## Acceptance criteria
- **Given** a sign-in on the production site, **then** the `Set-Cookie` header has `Secure`, and the session still works on a phone and on a desktop.
- **Given** `curl -H 'Origin: https://example.com' -i https://zugzwang-theory.com/api/auth/me`, **then** the response has no `Access-Control-Allow-Origin` header.
- **Given** `task start` locally, **then** sign-in, drills and the explorer work through the Vite proxy.
- `cargo test` covers the cookie attributes (the flag on and off).

## Tasks
1. `COOKIE_SECURE` in `config.rs`, the flag in `set_session_cookie` and `clear_session_cookie`, CORS layer removed, tests.
2. Deploy on compose and check the headers.
3. CLAUDE.md: the auth note (cookie attributes, same-origin only).

## Out of scope
- CSRF tokens (`SameSite=Lax` plus JSON requests cover the current forms; revisit if a cross-site form is ever added).
- Security headers at the edge (host nginx now, Traefik in K07).

## Evidence (2027-01-02, local)

`tower-http` was only used for `CorsLayer`, so the dependency is removed (it stays in `Cargo.lock` as a dependency of other crates).

**Headers** (backend on :3000, Vite on :5173):
```
curl -i -H 'Origin: https://example.com' localhost:3000/api/auth/me
HTTP/1.1 401 Unauthorized                      (no Access-Control-* header)
curl -i -X OPTIONS -H 'Origin: https://example.com' -H 'Access-Control-Request-Method: POST' localhost:3000/api/auth/login
HTTP/1.1 405 Method Not Allowed                (no preflight answer)
register through the Vite proxy:
set-cookie: session=<redacted>; HttpOnly; SameSite=Lax; Secure; Path=/; Max-Age=2592000
```

**Browser** (headless Chromium, Playwright): through Vite at `http://localhost:5173`, the `Secure` cookie is stored (`secure: true, httpOnly: true, sameSite: Lax`) and sent: sign-up, `/api/auth/me` 200, builder, drill and explorer work. Same through the frontend image on a Pixel 7 profile. `COOKIE_SECURE=false` was not needed.

**Tests**: `session_cookie_attributes_secure`, `session_cookie_without_secure_flag`, `cleared_cookie_matches_and_expires` (the clearing cookie carries the same attributes and `Max-Age=0`), `cookie_secure_defaults_to_true` (unset, empty or unknown values stay secure; `false`, `0`, `no`, `off` turn it off).

**Left for the operator**: deploy on compose, then the two production checks in the acceptance criteria (Set-Cookie on a real sign-in, on a phone and a desktop; no `Access-Control-Allow-Origin` with a foreign `Origin`).
