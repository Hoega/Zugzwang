# K06: Zugzwang on k3s, detailed stories

This folder breaks down platform story **K06** (`~/carnetdecuisine/docs/us/k3s/K06-zugzwang-on-k3s.md`) into stories. Zugzwang's backend, frontend and Postgres move from Docker Compose on the VPS to the single-node k3s cluster that Flux manages from the carnetdecuisine repository. Written 2027-01-01. Nothing here has been built yet.

## References

Section references point to files in the carnetdecuisine repository, which is the platform's source of truth:

- **P§n**: `docs/PLATFORM.md` §n (P§3 decisions, P§3.2 what K01 to K04 found, P§5 guardrails, P§6 resource budget, P§8 access and break-glass, P§9 open decisions).
- **OBS§n**: `docs/OBSERVABILITY.md` §n (§7 is the stack that will watch Zugzwang).
- **K0n**: `docs/us/k3s/K0n-*.md`. K06 is the parent story.
- **carnet CLAUDE.md**: its "Single points of failure" table and "Reliability (SRE approach)" rules. They apply to these stories too: every dependency is classified, the delivery path stays out of the serving path, every guardrail has a break-glass path, and runbooks are written for someone who is not the operator.

This repository's `CLAUDE.md` applies to everything these stories change here: SvelteKit 5 runes, shakmaty as the only source of FEN, mobile-first UI (so every cutover check includes a phone), and the Taskfile as the entry point.

## Stories

| # | Story | Depends on | Delivers | Size |
|---|---|---|---|---|
| K06-01 | [Packaging prerequisites](K06-01-packaging-prerequisites.md) | none | health endpoints, graceful shutdown, JSON logs, runtime and toolchain upgrade (Node, Rust, Debian trixie), Dockerfiles ready for CI (refresh argument, labels), static frontend image, local scan baseline | M |
| K06-02 | [CI: build, scan, sign, push to GHCR](K06-02-ci-ghcr.md) | K06-01 | GitHub Actions: checks, two images and a chart, SBOM, grype gate, cosign, digests pinned in the chart, weekly rebuild | M |
| K06-03 | [Helm chart: backend, frontend, route, NetworkPolicies](K06-03-helm-chart.md) | K06-01 (K06-02 to publish) | `deploy/charts/zugzwang`: Deployments, Services, HTTPRoute, NetworkPolicies, schema, helm test, kind test | M |
| K06-04 | [Postgres in the cluster](K06-04-postgres.md) | K06-03, decision D1 | Postgres StatefulSet (or CloudNativePG) on a retained PVC, sized, metrics, pod-kill test | M |
| K06-05 | [Flux wiring, namespace and secrets](K06-05-flux-and-secrets.md) | K06-02, K06-03, K06-04, **carnet K05 done** | namespace `zugzwang`, Flux source and Kustomization, HelmReleases, Secrets through `secrets.sh`; the stack runs on the VPS with an empty database, serving nobody | M |
| K06-06 | [Backups and restore drill](K06-06-backups.md) | K06-04, K06-05; **off-host part blocked on P§9.1** | daily `pg_dump` CronJob, retention, backup alerts, restore script, restore into a scratch database | M |
| K06-07 | [Telemetry](K06-07-telemetry.md) | K06-05, carnet OBS US 08 | logs in Loki, RED metrics from Traefik, Postgres metrics, alerts and runbooks, a probe on the public domain, deploy annotations | M |
| K06-08 | [Migration rehearsal and cutover runbook](K06-08-migration-rehearsal.md) | K06-05, K06-06, K06-07 | comparison script, timed rehearsal, both rollback paths rehearsed, `docs/runbooks/zugzwang-cutover.md`, downtime budget | M |
| K06-09 | [Cutover](K06-09-cutover.md) | K06-08 (rehearsal less than 7 days old) | production served from the cluster; compose stopped but kept | S |
| K06-10 | [Compose removal and docs](K06-10-compose-removal.md) | K06-09 + 7 days without trouble | compose, volume, cron, `/var/www/zugzwang` and old deploy tasks removed; CLAUDE.md rewritten | S |
| K06-11 | [Hash session tokens](K06-11-session-token-hashing.md) | none; **live in production before K06-08** | `sessions.token_hash` instead of raw tokens, so dumps are no longer live credentials (D8 becomes moot) | S |
| K06-12 | [Secure cookie, no open CORS](K06-12-cookie-and-cors.md) | none; recommended before K06-09 | `Secure` on the session cookie, `CorsLayer` removed | S |

K06-11 and K06-12 are application security fixes found while writing K06, not k3s work. They ship on compose through the current deploy. K06-11 is a prerequisite because it changes what every K06 dump contains.

Sizes: S is up to a day, M is a few days, L is a week or more. K06 as a whole is L, as the platform README says.

## Order

```
K06-01 ──► K06-02 ──────────────┐
   └─────► K06-03 ──► K06-04 ───┴─► K06-05 ──┬─► K06-06 ──┐
                                             └─► K06-07 ──┴─► K06-08 ──► K06-09 ──(7 days)──► K06-10 ──► carnet K07
K06-11 (on compose) ────────────────────────────────────────► K06-08
K06-12 (on compose) ───────────────────────────────────────────────────► K06-09 (recommended)
carnet K05 (done, kind released) ─► K06-03 and K06-04 testing on kind
carnet K05 (done) ────────────────► K06-05
carnet OBS US 08 (done) ──────────► K06-07
PLATFORM.md §9.1 (decided) ───────► off-host part of K06-06 (does not block the cutover, see K06-06)
```

- **K06-01, K06-02, K06-11 and K06-12 can start now.** They need no cluster.
- **K06-03 and K06-04 wait for carnetdecuisine's kind cluster.** The K05 work currently owns it. Start them once K05 releases kind. If waiting is a problem, use `task k3s:dryrun` in `~/carnetdecuisine` (the same k3s and config as the VPS, in a container) after agreeing on it with whoever runs K05. Never run both on the same cluster at once.
- **K06-02's grype gate needs K06-01's runtime upgrade.** Node 25 (end of life), `rust:1.88` and Debian bookworm are likely to fail `grype --fail-on high` on the first scan. K06-01 upgrades them and records a local scan baseline before CI exists.
- **K06-05 and later wait for carnet K05**, as the platform README orders. K05 proves the path Zugzwang then follows: host nginx proxying to Traefik's NodePort, trusted forwarded headers, pod images pulled with the GHCR token.
- **The cutover (K06-09) does not wait for P§9.1**, but only if the interim off-host copy in K06-06 is in place: a manual, encrypted copy to the laptop before the cutover and then every week. The operator decides whether that interim is acceptable (decision D10).

## Cross-repository work

K06 touches two repositories. This folder only describes the work. Nothing in `~/carnetdecuisine` was changed while writing it.

| Where | What |
|---|---|
| Zugzwang (this repository) | application packaging changes (K06-01), Dockerfiles, CI workflow, chart, `deploy/apps/zugzwang` and the VPS overlay, scripts, runbooks, CLAUDE.md, the nginx conf |
| carnetdecuisine | namespace and Pod Security labels, default-deny policy, the Flux source and Kustomization for Zugzwang, a retained StorageClass (D7), `secrets.sh` and `docs/runbooks/secrets.md`, observability NetworkPolicies (OTLP and scrapes from `zugzwang`), alert rules (D12), prober target (D11), PLATFORM.md §3.2, §6, §10 and the "Single points of failure" table |

Each story lists its carnetdecuisine tasks under **In carnetdecuisine**. **None of them starts before K05 is done**, so they cannot collide with the K05 work in the same files (`namespaces.yaml`, `secrets.sh`, `flux-system/`, `rules/`, PLATFORM.md).

## Open decisions

Every decision that is the operator's to take is listed in [open-decisions.md](open-decisions.md), with its trade-offs and a recommendation. None of them is decided here. Blockers:

- **D1** (Postgres: StatefulSet or CloudNativePG) blocks K06-04.
- **P§9.1** (off-host backup target, platform decision) blocks the off-host part of K06-06 and the K08 drill. It does not block the cutover if D10's interim is accepted.
- **D15** (window and announcement) blocks K06-09.
- **Q1** (is the default `changeme` account still in production?) should be answered now, independently of K06: see Questions in open-decisions.md.

## Common definition of done

On top of the platform README's definition of done:

- Everything the cluster runs for Zugzwang comes from a chart published by CI, reconciled by Flux. No hand-applied manifest stays. The cutover's temporary `kubectl scale` is the one exception, and it is written in the runbook.
- No secret in git. This repository is **public** (`gh repo view`: `PUBLIC`), so the rule is stricter here than in carnetdecuisine: no hostname-specific token, no password, no dump, no `.env` content, not even in an example or a test fixture.
- Every pod has requests and limits, runs as non-root with no capabilities and `RuntimeDefault` seccomp, uses a read-only root filesystem, and has a NetworkPolicy that allows only its job (P§5). The namespace enforces Pod Security `restricted`.
- Commands the operator pastes on the VPS follow carnet CLAUDE.md "Commands for the operator to paste": one line each, no heredocs. Anything longer goes in a script in this repository that is copied with `scp` and run with `sh`.
- Each risky step has a rollback that was tested before it is used.
- `cargo test`, `npm run check`, and `task k8s:check` (added in K06-03) pass locally and in CI.
- This repository's CLAUDE.md, and P§3.2, §6 and §10 in carnetdecuisine, are updated when a decision or the deploy flow changes.
- Evidence goes inline, in an "Evidence" section appended to the story when it is done (as in carnetdecuisine): command outputs with no secrets and no personal data, timings, measured numbers.
- Work goes directly to `main`, with no pull requests (as in carnetdecuisine).
