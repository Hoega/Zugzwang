# K06-12: Secure session cookie and no open CORS

Status: to do. Depends on: none. Not a k3s change: ship it soon, on compose, independently of K06 (recommended before the cutover, so the migration changes nothing else). Refs: `backend/src/routes/auth.rs` (`set_session_cookie`), `backend/src/main.rs` (`CorsLayer`).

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
