# K06: open decisions

These decisions are the operator's to take. Each one has the options, their trade-offs, a recommendation, and the story it blocks. Once you decide one, write the outcome here (date, choice) and in P§3.2 in carnetdecuisine, and remove "open" from the story that depends on it.

Status on 2027-01-01: all open.

**Review, 2027-01-01**: a review of the K06 plan agreed with the recommendations of D1 to D10 and D12 to D19. **This is not the operator's decision**: each stays open until the operator confirms it, and then the outcome is written under it. Notes from that review are under D8, D10, D11 and D12.

**Operator, 2027-01-02**: Zugzwang is low priority; best effort. The recommendations stand as working defaults, so whoever picks up a story applies them without asking again. Questions Q5 and Q6 stay open and do not block the early stories.

## D1. Postgres: plain StatefulSet or the CloudNativePG operator

Blocks: K06-04 (and the shape of K06-06).

| | A. Plain StatefulSet (`postgres:16` official image) | B. CloudNativePG (CNPG) operator |
|---|---|---|
| What runs | one pod, one PVC, a `pg_dump` CronJob | the operator Deployment (its CRDs and a validating and mutating webhook), a `Cluster` object, one instance pod |
| Memory | Postgres only (~150 MiB at this size) | Postgres plus the operator (~100 to 150 MiB), against a budget of ~350 MB for all of Zugzwang (P§6) |
| Backups | logical dumps, RPO 24 h, restore = `pg_restore` (simple, version-portable, easy to drill) | physical base backups plus WAL archiving to object storage (barman-cloud plugin): PITR, RPO of minutes. **Needs an S3-compatible target**, which is exactly P§9.1, still open |
| Operations | everything by hand, but there is little to do: restarts, minor image bumps, a major upgrade through dump and restore | declarative: switchover, minor upgrades, `pg_hba` and parameters as fields, a PodMonitor, a `kubectl cnpg` plugin; one more component to upgrade and read the release notes of |
| Failure modes | few and well known | the operator's webhook sits in the admission path of its own objects: with the operator down, a `Cluster` cannot be changed (the running database is unaffected); CRD upgrades come with operator upgrades |
| Pod Security `restricted` | works with `runAsUser: 999`, `fsGroup: 999`, and an `emptyDir` for the socket directory and `/tmp` (the image starts as root by default) | CNPG images run non-root and are built for `restricted` |
| Learning value (the platform is an SRE exercise, P§1) | low | high: an operator-managed stateful workload, PITR, what platform teams run |
| Rollback to compose (K06-08) | same image family and major on both sides | still logical dumps for the move; CNPG's own backups do not help with compose |

**Recommendation: A, the plain StatefulSet, for K06.** It matches the platform story's own recommendation. One database of a few MB with a handful of users does not need PITR. A has fewer moving parts during the riskiest step (the data move). And B's main benefit, continuous WAL archiving, needs the off-host object store that P§9.1 has not chosen yet. Revisit after K08 as an optional exercise: once an S3 target exists, moving from A to B is a dump and restore into a CNPG `Cluster`, the same procedure as K06-08, rehearsed the same way.

Rejected for both options: the Bitnami chart and images (Broadcom moved the free catalog to a legacy, unmaintained repository in 2025), and keeping Postgres in compose while the apps move (K07 removes Docker).

## D2. Frontend: static image served by nginx, or the backend serves the files

Blocks: K06-01, K06-03.

- **A. `nginx-unprivileged` image** (recommended). The SvelteKit build copied into `nginxinc/nginx-unprivileged:<version>-alpine`, with a small `nginx.conf`: SPA fallback to `index.html`, long-lived caching for hashed assets, `application/wasm` for Stockfish. No application code change, which fits K06's "no code change beyond packaging". Cost: a second image, a second Deployment, a second NetworkPolicy, about 10 MiB of RAM, one more image to scan.
- **B. The backend serves the static files** (`tower-http` `ServeDir` with an `index.html` fallback, files copied into the backend image). One image, one pod, one route. But it is an application change (routing order with `/api`, cache headers written in Rust), and every frontend change rolls the backend.
- **C. Keep the static files on host nginx** (`/var/www/zugzwang`) until K07. Rejected: it still needs the VPS to build or copy files, which is what CI and Flux replace, and K07 removes host nginx anyway.

Recommendation: **A**.

## D3. Releases: one HelmRelease, or Postgres in its own

Blocks: K06-03, K06-05.

- **A. One chart, one HelmRelease** (backend, frontend, Postgres, backup CronJob). Simplest. But every app deploy, including the weekly rebuild that rolls out every Sunday, re-renders the Postgres StatefulSet, and a failed upgrade rolls back the whole release, Postgres included. A template mistake in a routine app change can restart the database.
- **B. One chart, two HelmReleases** (recommended). `zugzwang-db` (`postgres.enabled: true`, `app.enabled: false`) and `zugzwang` (the reverse), both from the same OCI chart, with `dependsOn` so the app waits for the database. App rollouts never touch the StatefulSet. A rollback by pin (P§8) pins both OCIRepositories, or only the app's.
- **C. Two charts** (`zugzwang`, `zugzwang-postgres`). The cleanest separation, but two chart versions, two CI packaging steps, and two version lines to keep in step.

Recommendation: **B**. It costs one extra HelmRelease object and removes the riskiest coupling.

## D4. Where the Flux objects live, and how Flux reads them

Blocks: K06-05.

The platform story (K06) and P§7 say Zugzwang's chart and manifests live in this repository, with a second `GitRepository` and a Kustomization `apps-zugzwang`. This repository is **public**, which changes the credential question.

Location:
- **A. This repository owns `deploy/apps/zugzwang/` and `deploy/clusters/vps/zugzwang/`** (OCIRepositories, HelmReleases, VPS values). carnetdecuisine owns the namespace, the default deny, the StorageClass, the `GitRepository` and the Flux `Kustomization` pointing at this repository. This is the platform-team pattern: the app team ships its release, the platform owns the cluster. Recommended, and what K06 says.
- **B. Everything in carnetdecuisine's `deploy/`.** No second source at all, because the chart comes from GHCR. Simpler, but the production values of Zugzwang live away from its code, and the exercise loses the multi-repository case.

Credential, if A:
- **A1. Read-only deploy key** (what K06 says). One more secret to rotate, one more row in the "Single points of failure" table.
- **A2. Anonymous HTTPS** (`https://github.com/Hoega/Zugzwang`, no `secretRef`), possible because the repository is public (recommended). No credential to store, rotate or lose. The risk: if the repository is made private one day, Flux fails closed on delivery (`READY False`, running pods unaffected) until a deploy key is added. Whoever can push to `main` controls production in both cases. The deploy key only reads, so it does not protect against that.

Recommendation: **A with A2**, and a note in the "Single points of failure" table that making this repository private requires adding a deploy key first.

## D5. GHCR package visibility for Zugzwang

Blocks: K06-02, K06-05.

- **A. Private** (the GHCR default and the P§3 rule), pulled with the existing `read:packages` token (Secret `ghcr-pull`, created in `zugzwang` by `secrets.sh`). No new credential: the token already reads every package of the account.
- **B. Public.** The source is public already, so the images reveal little more (a built binary, the bundle, an SBOM). No pull secret needed for Zugzwang. But it adds a second policy next to P§3, and making a package public is hard to undo.

Recommendation: **A**. It is one more namespace in `GHCR_NAMESPACES`, not one more credential, and one rule for the whole platform.

## D6. Postgres major version during the move

Blocks: K06-04, K06-08.

- **A. Stay on 16** (recommended). Compose runs `postgres:16`. Check the running minor with `SELECT version()` and use the same or a newer 16.x. One change at a time. **Rollback B in K06-08 (cluster dump restored into compose) needs this**: `pg_restore` 16 cannot reliably read an archive from `pg_dump` 17 or 18.
- **B. Move to 17 or 18 during the move.** A dump and restore is the cheap moment for a major upgrade, and 16 is supported only until November 2028. But it adds a variable to the riskiest step and breaks the easy rollback.

Recommendation: **A**. Plan the major upgrade as its own story after K06-10, using the same dump, restore and compare procedure, once compose is gone and no rollback to it is needed.

## D7. Retained storage for the Postgres PVC

Blocks: K06-04.

k3s's `local-path` StorageClass has `reclaimPolicy: Delete`: if the PVC is deleted (by hand, by a Flux prune, or by deleting the namespace), the data directory is deleted too. `local-path` does not enforce the requested size either.

- **A. A `local-path-retain` StorageClass** (same provisioner, `reclaimPolicy: Retain`, `WaitForFirstConsumer`) in carnetdecuisine's `deploy/infrastructure`, used by the Postgres `volumeClaimTemplate` (recommended). A deleted PVC leaves a `Released` PV and its directory on disk. The runbook explains how to rebind it.
- **B. Patch the PV to `Retain` by hand after creation.** One command, but it is a hand step that a rebuild forgets.
- **C. Rely on the StatefulSet** (PVCs from a `volumeClaimTemplate` survive a `helm uninstall` and are not in Flux's inventory). This protects against the release being removed, not against a namespace deletion.

Recommendation: **A** (C comes for free with it). The cost is one small platform object, and it is reusable.

## D8. Session tokens in routine backups

Blocks: K06-06.

`sessions.token` is stored in clear (`backend/src/auth.rs`), so a dump that includes `sessions` holds live 30-day credentials. Password hashes (Argon2id) and e-mails are in every dump anyway.

- **A. Exclude session data from the daily dumps** (`--exclude-table-data=sessions`; the table definition stays) (recommended). A restore from backup signs everyone out, and nothing else is lost. The migration dump (K06-08) **keeps** sessions, so nobody has to sign in again after the cutover.
- **B. Include them.** A restore keeps people signed in, but every copy of every dump, off-host ones included, is a credential store.

Recommendation: **A**. Either way, off-host copies are encrypted (K06-06).

**Moot: [K06-11](K06-11-session-token-hashing.md) is built (2027-01-02, live once deployed)** (the review's advice: hash the tokens before the cutover). With only hashes in `sessions`, every dump is complete and no exclusion is needed: K06-06 drops `--exclude-table-data=sessions`. D8 only matters if K06-11's deploy is delayed past K06-06.

## D9. Backup schedule and retention

Blocks: K06-06.

Recommendation: daily at **03:30 Europe/Paris**, which is before the 04:00 unattended-upgrades reboot window and clear of k3s etcd snapshots at 00:00, 06:00, 12:00 and 18:00 UTC. Keep **14 days** on-host (the platform story's number), and weekly off-host copies kept for 8 weeks once P§9.1 is decided. With a database of a few MB, the storage cost is negligible. The real limit is that on-host dumps sit on the same disk as the database.

## D10. Off-host backups before P§9.1 is decided

Blocks: K06-09 (whether the cutover can go ahead without P§9.1).

P§9.1 (S3-compatible bucket, or a weekly pull to the laptop) is a platform decision and is **not** taken here. What Zugzwang needs from it: a few MB per dump, weekly or more often, client-side encryption (dumps contain e-mails, password hashes and, under D8-B, sessions), a restore path that does not need the cluster.

Before it is decided:
- **A. Interim manual copy** (recommended): the operator copies the latest dump to the laptop with `scp`, encrypted with `age` to a key kept in the password manager, right before the cutover and then weekly, with a calendar reminder. It is honest about being manual, and it is the "weekly pull to the laptop" option of P§9.1 done by hand, so nothing is wasted.
- **B. Wait for P§9.1 before the cutover.** Cleanest, but it couples K06 to a platform decision. Today, compose has no off-host backup either.

Recommendation: **A**, plus a `ZugzwangBackupOffHostStale` alert once P§9.1 automates the copy. Review note: A is a stopgap; P§9.1 remains the real fix.

## D11. Long-term probe on the public domain

Blocks: K06-07 (long-term part only; the cutover uses a laptop loop in any case).

- **A. Extend carnetdecuisine's prober** (OBS US 07) with a second, unauthenticated target: `GET https://zugzwang-theory.com/` (index contains the app's root element) and `GET /api/health` (K06-01) (recommended). The prober already exists, already emits OTLP, and already has dashboards and alerts.
- **B. blackbox_exporter plus a Prometheus `Probe`.** The standard tool, but one more component (~20 to 30 MiB) for one target.
- **C. Nothing beyond Traefik metrics.** Misses everything outside the cluster: DNS, TLS, host nginx.

Recommendation: **A**. It is a change in carnetdecuisine, and the prober stays read-only.

Review note: A depends on carnetdecuisine's OBS US 07 (the prober), which is not built yet. Until it exists, K06-07 relies on Traefik metrics, pod logs and pod readiness, and the cutover on the laptop probe loop.

## D12. Where Zugzwang's alert rules live

Blocks: K06-07.

- **A. In carnetdecuisine** (`deploy/observability/rules/zugzwang.yml`, generated into a `PrometheusRule` by `task obs:rules`, tested with `promtool` in carnet's CI, routed by the existing Alertmanager tree) (recommended). One rules pipeline, already tested.
- **B. A `PrometheusRule` in Zugzwang's chart.** The app owns its alerts (the platform-team pattern), but Zugzwang's CI would need `promtool` and its own tests, and the rules would be split over two repositories.

Recommendation: **A** for now, runbooks in this repository (`docs/runbooks/`). Move to B if Zugzwang grows its own SLOs.

Review note: B is a reasonable alternative, because the rules then version with the app. Either works. A keeps `promtool` tests and a single routing file.

## D13. OTLP traces and metrics from the backend

Blocks: nothing in K06 (it is scoped out unless you decide otherwise).

- **A. Later, in its own story** (recommended). For the cutover, pod logs (Collector to Loki), RED metrics per route prefix from Traefik, Postgres metrics, and the probe cover what needs watching. Instrumenting Axum with `tracing-opentelemetry` is an application change, which K06 scopes out.
- **B. In K06-07.** Richer cutover supervision (per-handler latency, SQL spans), but it means new dependencies and code in the backend, and that changes the application during a migration.

Recommendation: **A**. The chart gets an `otlp` NetworkPolicy switch now (off), so the later story only flips it.

## D14. Database password in the cluster

Blocks: K06-05.

- **A. A new random password** (`openssl rand -hex 32`, hex so it is safe inside the connection URL) (recommended). A rotation for free. `pg_dump` does not carry role passwords, so the migration does not care. Compose keeps its own password, which rollback needs.
- **B. Reuse `POSTGRES_PASSWORD` from `/root/Zugzwang/.env`.** Nothing new to generate, but the old secret lives on in the new system.

Recommendation: **A**.

## D15. Cutover window and announcement

Blocks: K06-09.

Facts to gather first (K06-08 task): request volume per hour over the last 4 weeks from host nginx's access log, the number of active users (`sessions` not yet expired, `review_log` in the last 30 days), the database size.

Recommendation: a 30-minute window, announced 7 days ahead through whatever channel the operator already uses with the users, at the quietest hour the logs show (likely a weekday early morning, Europe/Paris, after the 04:00 reboot window). Expected write downtime is under 10 minutes (K06-08 measures it). Registration is open, so unknown users exist: the maintenance page (D16) informs them.

## D16. Maintenance page during the window

Blocks: K06-09.

- **A. A static 503 page** from host nginx for the duration (a prepared `nginx/zugzwang-maintenance.conf`, swapped in and reloaded) (recommended). Users see "back in a few minutes" instead of API errors in a half-working SPA. It is also what stops writes at the edge, before the compose backend stops.
- **B. No page.** Stopping the backend gives 502s on `/api/*` while the SPA still loads. Confusing, and writes fail inside the app.

Recommendation: **A**.

## D17. How the cluster backend is held at zero replicas during the restore

Blocks: K06-08.

- **A. `flux suspend helmrelease zugzwang` then `kubectl scale --replicas=0`**, and `flux resume` afterwards (recommended). It takes effect in seconds, and the runbook records it as the one sanctioned hand change. Flux reconciles it back on resume.
- **B. A value in git** (`backend.replicas: 0`), pushed and reconciled. Pure GitOps, but each step waits 1 to 2 minutes for Flux and needs GitHub to be up, which eats into the downtime budget twice.

Recommendation: **A**, with B as the fallback if the operator prefers no hand change. K06-08 times both in rehearsal.

## D18. Keeping the Postgres image current

Blocks: K06-04.

The backend and frontend get a fresh build every week (K06-02). Postgres is a third-party image: pinned by tag and digest in git, it never changes on its own (with `IfNotPresent`, a floating tag would not update either).

- **A. Pin `postgres:16.<minor>-trixie@sha256:…` in the chart values, with a weekly CI job that scans the pinned image with grype (report only) and opens nothing, and a monthly manual bump** (recommended). Bumping is a commit, and a minor bump is a pod restart (seconds of API errors, announced or not: D15's users barely notice).
- **B. Renovate** to propose the bumps. Better, but Renovate works through pull requests. The operator does not use them in carnetdecuisine (carnet CLAUDE.md), and Zugzwang's history shows direct pushes to `main`.

Recommendation: **A** now, and B if the operator starts using pull requests.

## D19. Lock Flux down to the `zugzwang` namespace

Blocks: K06-05.

The Flux Kustomization that reads this repository applies whatever `deploy/clusters/vps/zugzwang` contains, with the kustomize-controller's cluster-wide rights, unless told otherwise. carnetdecuisine's own Kustomizations run that way. They are the platform, so that is expected.

- **A. A dedicated service account** (`serviceAccountName: zugzwang-reconciler` on `apps-zugzwang`) bound to a Role in `zugzwang` only (recommended). A mistake or a bad commit in this repository can only affect Zugzwang, never Traefik, Flux, the observability stack or carnetdecuisine. Flux's documented multi-tenancy pattern, for one tenant. Cost: the RBAC objects, and the HelmReleases run with that account too (`serviceAccountName` on the HelmRelease, or the Kustomization's default). Rehearse on kind before the VPS.
- **B. No lockdown**, like carnetdecuisine's Kustomizations. Simpler. The blast radius of a bad commit is the whole cluster.

Recommendation: **A**. It is the one place where a second repository enters the platform, and the guardrail has a break-glass path: the platform repository can always override or suspend `apps-zugzwang`.

## Questions (not decisions, but answers change the stories)

1. **Default account from migration 003: check production now, independently of K06.** `003_users_and_sessions.sql` creates user `default` (id `00000000-0000-0000-0000-000000000001`) with the password `changeme`. The check needs no login and sends no credential: if the stored hash is still the one the migration wrote, the password was never changed. Read-only, on the VPS:

   `docker compose -f /root/Zugzwang/docker-compose.prod.yml exec -T db psql -U zugzwang -d zugzwang -tAc "SELECT username, password_hash = '\$argon2id\$v=19\$m=19456,t=2,p=1\$EKhZgOG2wAY+i4dUmV/6xw\$G2nKzxje8vjk4zHlsjWgzWGbD9BQPEEKUMaT8cR8Z94' AS still_changeme FROM users WHERE id = '00000000-0000-0000-0000-000000000001'"`

   - `t`: the default password is live. Change it now (sign in as `default`, then `POST /api/auth/change-password` from the UI), or delete the account if nobody uses it. Its repertoires belong to it (migration 003 moved the pre-auth repertoires there), so check before deleting.
   - `f`: the password was changed.
   - no row: the account is gone.
2. ~~**Session tokens in clear**~~: now [K06-11](K06-11-session-token-hashing.md), before the cutover (review's advice).
3. ~~**Session cookie without `Secure`, CORS `Any`**~~: now [K06-12](K06-12-cookie-and-cors.md), soon, not K07 (review's advice: the site is already HTTPS-only, so the missing flag is a bug today).
4. ~~**Toolchain ages**~~: folded into [K06-01](K06-01-packaging-prerequisites.md). The review pointed out that grype would likely fail K06-02's gate on the first scan otherwise.
5. **Who uses Zugzwang?** Registration is open. Besides the operator, are there users to announce the window to, and through which channel (D15)?
6. **Is `LICHESS_API_TOKEN` still needed?** The explorer proxy works anonymously with lower rate limits. If it is not needed, `zugzwang-env` and one secret disappear.
7. **Pull requests.** Default applied (review's suggestion, operator to object if wrong): keep pushing to `main`, no pull requests. CI's `pull_request` trigger stays for forks of the public repository.
8. **Where K06 evidence goes.** Default applied (same): inline, in an "Evidence" section of each story. Written into the README's definition of done.
