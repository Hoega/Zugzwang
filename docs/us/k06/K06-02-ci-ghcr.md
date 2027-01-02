# K06-02: CI: build, scan, sign, push to GHCR

Status: written and checked locally (2027-01-02, branch `wip/k06-no-cluster`, commit `4678c31`). **Never run on GitHub**: it needs a push to `main`; tasks 4 and 5 are open. Depends on: K06-01 (including its runtime upgrade and clean local scan baseline: without them, the gate fails on the first run). Decisions: D5 (package visibility), D18 (Postgres image scan). Refs: K02 and P§3.2 K02 (the model), P§3 (delivery, registry, image refresh), carnet `.github/workflows/ci.yml`.

## Story
**As** the operator,
**I want** every push to `main` tested, both images built once, scanned, signed and published with a chart that pins their digests,
**so that** the VPS no longer builds anything, every deploy runs a known, scanned artifact, and Flux picks up new versions on its own, like carnetdecuisine.

## Rules
- **Workflow** `.github/workflows/ci.yml`, same structure as carnetdecuisine's:
  - Triggers: `pull_request`, `push` to `main`, weekly `schedule` (`cron: "15 5 * * 0"`, `timezone: Europe/Paris`, after carnetdecuisine's 05:00 run so the two do not compete for the same GHCR cache window), `workflow_dispatch` with the `scan_only_image` gate-test input.
  - Workflow default `permissions: contents: read`. Only `publish` gets `packages: write` and `id-token: write`.
  - Concurrency: one run per ref, newer cancels older.
  - Every third-party action is pinned by commit SHA, **the same SHAs as carnetdecuisine** (P§3.1, "CI actions"), so both repositories bump together.
  - **Public repository**: use `pull_request`, never `pull_request_target`. Fork PRs run checks without secrets and never reach `publish` (`if: github.event_name != 'pull_request' && github.ref == 'refs/heads/main'`). `actions/checkout` with `persist-credentials: false`.
- **Job `checks`** (pull requests and `main`), through the Taskfile so CI and the laptop run the same thing:
  - `task backend:check`: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` (the tests need no database: no `query!` macros, `sqlx::migrate!` only embeds files).
  - `task frontend:check`: `npm ci`, `npm run check`, `npm run build`.
  - `task k8s:check` (from K06-03): `helm lint`, a render with the kind and VPS values, kubeconform with the Gateway API and Flux schemas, and the chart's negative schema tests.
  - Toolchain pinned: Rust from `rust-toolchain.toml` (new, matching the Dockerfile's builder), Node as in CLAUDE.md, Task, helm `v4.3.3` (P§3.1).
- **Job `audit`**, report only (`continue-on-error: true`), like carnet's govulncheck: `cargo audit` (RustSec) and `npm audit --omit=dev`. Make it blocking later, once the backlog is clean.
- **Job `publish`** (`main` only, `needs: checks`), for each image, `ghcr.io/hoega/zugzwang-backend` and `ghcr.io/hoega/zugzwang-frontend`:
  1. buildx build with `load: true`, `push: false`, `pull: true`, `provenance: false`, `sbom: false`. Tag = full 40-character SHA, **no `latest`**. Build args `GIT_SHA`, plus `APT_REFRESH` (backend) or `APK_REFRESH` (frontend) set to the UTC date. Registry cache in its own private package (`ghcr.io/hoega/zugzwang-backend-cache:buildx`, `mode=max`). The Rust build takes minutes without it.
  2. `task image:scan` (the same pinned syft and grype images as carnet, P§3.1): CycloneDX SBOM, then `grype --only-fixed --fail-on high`. **A fixable High or Critical vulnerability fails the publish** and names the package. The SBOM is uploaded as a run artifact.
  3. `docker push`, then read the digest back from the registry (`docker buildx imagetools inspect`). Everything after uses `repository@digest`.
  4. `cosign sign` and `cosign attest --type cyclonedx`, keyless (GitHub OIDC), then `cosign verify` and `verify-attestation` with the identity `https://github.com/Hoega/Zugzwang/.github/workflows/ci.yml@refs/heads/main`. Rekor is public, and so is the repository, so nothing new is exposed.
  5. **Chart last**: write both digests into the packaged chart's `values.yaml` (`backend.image.digest`, `frontend.image.digest`, with `sed` in the throwaway checkout, never committed; git keeps `""`), then `helm package --version $(scripts/chart-version.sh) --app-version $GITHUB_SHA` and `helm push` to `oci://ghcr.io/hoega/charts` (package `charts/zugzwang`). Check that the published chart's values pin both digests and that `helm show chart --devel` is this build.
  - `scripts/chart-version.sh`: a copy of carnet's (`0.0.0-<UTC yyyymmddhhmmss>`), so Flux's semver range `>=0.0.0-0` picks the newest build.
  - Summary in `$GITHUB_STEP_SUMMARY`: both image references, the chart version, its `appVersion`.
- **Postgres image (D18)**: a `scan-thirdparty` step in the weekly run scans the digest pinned in the chart's `postgres.image` with the same grype call, **report only**. It never blocks a release. It tells the operator when a bump is due.
- **Weekly rebuild** on the current `main`: fresh `APT_REFRESH` and `APK_REFRESH`, new digests under the same SHA tag, new chart version, so Flux rolls the backend and frontend once a week (the pattern P§3.2 K02 chose). It replaces `scripts/refresh-images.sh` and its cron, which K06-10 removes. Postgres is not rebuilt (D18).
- **GHCR packages (D5, recommended private)**: `zugzwang-backend`, `zugzwang-frontend`, `charts/zugzwang`, and the cache packages. Check that each is linked to the repository (through the `org.opencontainers.image.source` label) so `GITHUB_TOKEN` can push to it. Visibility stays private unless D5 says otherwise.
- **Retention**: same open question as carnetdecuisine (P§3.2 K02, "Retention"). Nothing is deleted automatically. Any future cleanup must keep the cosign referrers and every digest a kept chart pins.
- **No deploy from CI.** Flux deploys (K06-05). `task deploy:vps` keeps working on compose until K06-10.

## Acceptance criteria
- **Given** a pull request (from a branch or a fork), **then** `checks` and `audit` run, nothing is published, and no secret is exposed to the fork's code.
- **Given** a push to `main`, **then** within 20 minutes (Rust build with a warm cache) GHCR has `zugzwang-backend:<sha>` and `zugzwang-frontend:<sha>`, both signed with an SBOM attestation, and a chart `0.0.0-<timestamp>` whose `appVersion` is that SHA and whose values pin both digests.
- **Given** the gate test (`workflow_dispatch`, `scan_only_image=debian:bookworm-20230612-slim` or another known-vulnerable image), **then** the publish fails and names a fixable High or Critical package.
- **Given** the weekly schedule with no new commit, **then** new digests and a new chart version appear, and the backend's apt layer was rebuilt (visible in the build log).
- **Given** two pushes in a row, **then** chart versions sort in push order, and the highest pins the second push's digests.
- `cosign verify` with the Zugzwang workflow identity succeeds on both published images. Verifying with carnetdecuisine's identity fails (identities are per repository).
- A failing `cargo test` on `main` stops `publish`.

## Tasks
1. Taskfile: `backend:check`, `frontend:check`, `chart:package` for local builds (`rust-toolchain.toml` and `image:scan` come from K06-01).
2. `scripts/chart-version.sh`.
3. `.github/workflows/ci.yml`: `checks`, `audit`, `publish` (two images, chart last), weekly `scan-thirdparty` step, concurrency, pinned actions.
4. First run. Set up the GHCR packages: private, linked to the repository.
5. Gate test, signature verification, weekly run (trigger it with `workflow_dispatch` once to prove the path).
6. README badge. CLAUDE.md "Commands" and a new "CI" section.

## Out of scope
- Deploying (K06-05). Image signature verification in the cluster (K08 option, shared with carnetdecuisine).

## Evidence (2027-01-02, local only)

**Decisions taken while building**
- **Chart steps wait for K06-03.** `task k8s:check` (checks job), packaging, the digest pin, the "highest chart is this build" check and `scan-thirdparty` run only when `deploy/charts/zugzwang/Chart.yaml` (or `values.yaml`) exists (`hashFiles`). Until then `publish` pushes and signs both images, and the summary says "chart: none yet". `task chart:package` stops with "No chart at deploy/charts/zugzwang yet (K06-03 adds it)".
- **Digests are written with yq** (`mikefarah/yq:4.55.1`, carnet's pinned version), not `sed`: the values have two nested `image.digest` keys, so carnet's single-line `sed` pattern is ambiguous. K06-03 must use `.backend.image.digest` and `.frontend.image.digest` (default `""`), and K06-04 `.postgres.image.repository` and `.postgres.image.digest`, which `scan-thirdparty` reads.
- **The checks job runs a throwaway `postgres:16` service** (credentials `ci-test-only`, reachable from the job only), so the database tests of K06-01 and K06-11 run in CI. `cargo test` still needs no database without `TEST_DATABASE_URL`.
- **Rust comes from `backend/rust-toolchain.toml`** through the runner's rustup: no setup action, so no action SHA outside carnet's list. No cargo cache action either (none in that list): the checks job compiles from scratch, a few minutes.
- **Audit**: `cargo install cargo-audit --locked --version 0.23.0`, then `task audit`, which runs both audits and fails if either does (the job is `continue-on-error`).
- **The identity check is two-sided**: after verifying with `https://github.com/Hoega/Zugzwang/.github/workflows/ci.yml@refs/heads/main`, the step fails if carnetdecuisine's identity also verifies.
- **No README badge**: this repository has no root README (only `frontend/README.md`, SvelteKit's template). Task 6 is done in CLAUDE.md ("Commands" and a new "CI" section).

**Static checks of the workflow**
```
actionlint 1.7.12 (rhysd/actionlint@sha256:b1934ee5…, shellcheck included): 0 errors, exit 0
yaml ok, jobs: ['checks', 'audit', 'publish', 'scan-thirdparty'] | triggers: ['pull_request', 'push', 'schedule', 'workflow_dispatch']
17 `uses:`, all pinned by 40-character SHA; set difference with carnetdecuisine's ci.yml: empty (same SHAs)
no pull_request_target; secrets.GITHUB_TOKEN only in publish (registry login, helm push)
```
Permissions: workflow default `contents: read`; only `publish` has `packages: write` and `id-token: write`. `publish` runs only when `github.event_name != 'pull_request' && github.ref == 'refs/heads/main'`, after `checks` (so a failing `cargo test` stops it).

**The jobs' tasks, run locally** (Rust 1.101.0, Node 26.15.1; Task 3.40.1 locally, 3.55.0 in CI):
```
task backend:check (with TEST_DATABASE_URL)  exit 0
  Rust 1.101 in rust-toolchain.toml and backend/Dockerfile
  test result: ok. 25 passed; 0 failed
task frontend:check                           exit 0
  svelte-check: 0 ERRORS 68 WARNINGS; vite build ✔ done
task image:scan on both HEAD images           No vulnerabilities found (both)
```

**Gate test, locally** (`task image:scan IMAGE=debian:bookworm-20230612-slim`, what `scan_only_image` runs): non-zero exit, 92 fixable High or Critical rows, for example:
```
libgnutls30   3.7.9-2   3.7.9-2+deb12u7   deb   CVE-2026-33845   Critical
perl-base     5.36.0-7  5.36.0-7+deb12u4  deb   CVE-2026-8376    Critical
```

**Audit, locally** (report only): `npm audit --omit=dev`: 0 vulnerabilities. `cargo audit`: 2 vulnerabilities and 1 warning, all in crates that are in `Cargo.lock` but not compiled (`cargo tree -e normal -i` prints nothing for them): `RUSTSEC-2026-0459` (`libsqlite3-sys`, sqlx's sqlite driver), `RUSTSEC-2023-0071` (`rsa`, sqlx's mysql driver), `RUSTSEC-2026-0543` (chrono unmaintained, warning). The image scan finds nothing. Backlog before making `audit` blocking: drop sqlx's unused drivers from the lockfile or record the ignores.

**Left to verify on the first runs** (none of this can run without a push):
1. First push to `main`: `checks` green on GitHub (rustup installs 1.101.0, the Postgres service, the npm cache), then `publish`. Time it: the acceptance target is 20 minutes with a warm cache; the first run has a cold one.
2. GHCR packages created by that push: `zugzwang-backend`, `zugzwang-frontend`, `zugzwang-backend-cache`, `zugzwang-frontend-cache` (and `charts/zugzwang` after K06-03). Check that each is private (D5) and linked to the repository (the `org.opencontainers.image.source` label), so `GITHUB_TOKEN` can push to it next time. If GHCR refuses a first push, link the package by hand in its settings.
3. `cosign verify` with the Zugzwang identity on both images, from the laptop (the negative check against carnet's identity runs in CI).
4. Gate test: run the workflow manually with `scan_only_image=debian:bookworm-20230612-slim`: `publish` fails and names the packages, nothing is pushed.
5. Weekly path: a manual run on `main` with no new commit gives new digests, and the build log shows `apt refresh: <date>` executed (not `CACHED`). The first Sunday run confirms the schedule's `timezone:` key.
6. A pull request from a fork: `checks` and `audit` run, `publish` is skipped.
7. After K06-03: the chart steps (yq pin, `helm push`, highest-version check), chart versions sorting in push order, and `task k8s:check` in `checks`.
