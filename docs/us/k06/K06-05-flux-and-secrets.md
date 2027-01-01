# K06-05: Flux wiring, namespace and secrets

Status: to do. Depends on: K06-02, K06-03, K06-04, **carnet K05 done**. Decisions: D3, D4, D5, D14, D19. Refs: K04 and P§3.2 K04 (Flux layout, remediation, rollback by pin, `secrets.sh`), K05 (the pattern this follows), P§8 (access, rollback, break-glass), carnet `deploy/k3s/secrets.sh`, `docs/runbooks/secrets.md`.

## Story
**As** the operator,
**I want** Flux to run Zugzwang's releases on the VPS from this repository's manifests and GHCR's charts, with secrets created out of band,
**so that** the new stack runs next to compose, on an empty database and serving nobody, until the cutover.

## Rules
- **Namespace `zugzwang`** (in carnetdecuisine `deploy/infrastructure/namespaces.yaml`): Pod Security `enforce`, `audit` and `warn` at `restricted`, `enforce-version: latest`. One owner per object (P§3.2 K04): the namespace belongs to carnetdecuisine's `infrastructure` Kustomization, never to this repository.
- **Default deny** in `zugzwang` (carnetdecuisine `deploy/infrastructure/networkpolicies.yaml`): `podSelector: {}`, Ingress and Egress. The chart opens the rest (K06-03).
- **Flux source (D4, recommended A with A2)**, in carnetdecuisine `deploy/clusters/vps/flux-system/`:
  - `GitRepository zugzwang`: `url: https://github.com/Hoega/Zugzwang` (anonymous, public repository; with A1, `ssh://` plus `secretRef: zugzwang-deploy-key`), `ref.branch: main`, `interval: 1m`, and `ignore` that keeps only `/deploy/` in the artifact, so application code never reaches the cluster.
  - `Kustomization apps-zugzwang`: `path: ./deploy/clusters/vps/zugzwang`, `sourceRef: GitRepository/zugzwang`, `dependsOn: [infrastructure, observability]`, `prune: true`, `wait: true`, `timeout: 15m`, `interval: 10m`, `retryInterval: 2m`. The same settings as `apps` (P§3.2 K04). `targetNamespace` is not set: every object names `zugzwang` explicitly.
  - **Guardrail (D19, recommended A)**: a Kustomization from another repository can create anything its service account can. Give `apps-zugzwang` a dedicated `serviceAccountName` (`flux-system/zugzwang-reconciler`, bound to a Role in `zugzwang` only, plus read access for Flux sources), so a change in this public repository can never touch another namespace. Flux impersonates that account. This is the multi-tenancy lockdown Flux documents, applied to one tenant.
- **This repository's Flux objects**:
  - `deploy/apps/zugzwang/`: two `OCIRepository` objects (`zugzwang-db`, `zugzwang`, both `oci://ghcr.io/hoega/charts/zugzwang`, `ref.semver: ">=0.0.0-0"`, `layerSelector` as carnet's) and two `HelmRelease` objects (D3):
    - `zugzwang-db`: values `app.enabled: false`, `postgres.enabled: true`.
    - `zugzwang`: values `app.enabled: true`, `postgres.enabled: false`, `dependsOn: [zugzwang-db]`.
    - Both with K04's remediation (`install.remediation.retries: 3`; `upgrade.cleanupOnFail`, `remediation.retries: 3`, `strategy: rollback`, `remediateLastFailure: true`), `test.enable: true` on the app release, `timeout: 5m`.
    - **Install strategy `RetryOnFailure` on `zugzwang-db`** (the OBS US 01 finding): a failed first install is retried as an upgrade, never uninstalled.
  - `deploy/clusters/vps/zugzwang/kustomization.yaml`: the base plus VPS patches: `secretRef: ghcr-pull` on both OCIRepositories (D5), `imagePullSecrets: [ghcr-pull]`, route hostname `zugzwang-theory.com`, Gateway `kube-system/web`, `networkPolicy.ingressController.namespace: kube-system`, `clusterCIDRs: [10.42.0.0/16, 10.43.0.0/16]`, `existingSecret.database: zugzwang-db`, `existingSecret.env: zugzwang-env`.
  - **Rollback by pin** (P§8): replace the semver range with one version on the OCIRepository in the VPS overlay, then push. The `zugzwang-db` source is pinned separately, so an app rollback does not touch Postgres. Written in `docs/runbooks/zugzwang-rollback.md`, which links to carnet's `docs/runbooks/rollback.md`.
- **Serving nobody before the cutover**: unlike carnetdecuisine (K04 deleted its HelmRelease until K05), Zugzwang's releases **do** run from this story on. Its data lives in its own database, so the two stacks share nothing. The cluster stack writes only to its own empty Postgres, and host nginx still sends every user to compose. The only way in is `curl -H 'Host: zugzwang-theory.com' http://127.0.0.1:30080/…` on the VPS. Any test account created there is dropped at the restore (K06-08).
- **Secrets through `secrets.sh`** (carnetdecuisine `deploy/k3s/secrets.sh`, idempotent, never prints a value, files in `/root/k8s-secrets/`, mode 700 and 600):
  - `zugzwang/ghcr-pull`: add `zugzwang` to `GHCR_NAMESPACES`, with the same token and `carnet/expires` annotation.
  - `zugzwang/zugzwang-db`: key `password`, from `/root/k8s-secrets/zugzwang-db-password`, a **new** value (D14), `openssl rand -hex 32`. `secrets.sh` refuses anything but 64 hex characters, because the value is expanded inside the connection URL.
  - `zugzwang/zugzwang-env`: key `LICHESS_API_TOKEN`, from `/root/k8s-secrets/zugzwang-lichess-token`, copied from `/root/Zugzwang/.env` (the token is not rotated: it is a Lichess personal token, and rotating it is optional). Optional: if the file is absent, the Secret is created empty and the backend calls Lichess anonymously. `secrets.sh` refuses a value with whitespace or a newline.
  - With D4 A1 only: `flux-system/zugzwang-deploy-key`, generated on the VPS like carnet's, with its public half added to this repository as a read-only deploy key.
  - All labelled `app.kubernetes.io/managed-by=secrets.sh`. `docs/runbooks/secrets.md` (in carnetdecuisine) lists each one: source, consumer, rotation. **Rotating `zugzwang-db`** means `ALTER ROLE zugzwang PASSWORD …` in Postgres, then the new file, then `secrets.sh`, then a backend restart. It is not just the Secret, because Postgres keeps its own copy after the first initialisation.
  - Run order on the first setup: Flux creates the namespace, `secrets.sh` creates the Secrets, then the releases become Ready. Until then, `zugzwang-db` fails on the missing Secret. This is expected and written in the runbook, as K04's note says for `ghcr-pull`.
- **Observability plumbing** (carnetdecuisine `deploy/observability/networkpolicies.yaml`): OTLP ingress to the Collector from `zugzwang` (OBS US 01 planned "and later zugzwang"; used once D13 is done), and Prometheus egress to `zugzwang` on 9187 (it may already scrape every namespace: check). K06-07 uses them.
- **Traefik and host nginx**: nothing changes here. Traefik already trusts forwarded headers from `10.42.0.1/32` (K05). Host nginx keeps proxying to compose until K06-09.
- **Single points of failure** (carnet CLAUDE.md table): a row for "Zugzwang's GitHub repository (Flux source)", delivery path, required for delivery, fails closed on delivery only. Also a row for `explorer.lichess.ovh`: serving path, **optional**, because only the opening explorer degrades. Prove it with failure injection (a NetworkPolicy that drops 443 egress on kind: the explorer panel shows its error state, drills and the builder keep working). Existing rows (GHCR, token, Flux) gain "and Zugzwang".
- **Budget**: both Postgres instances (compose and cluster) run until K06-10. Check host `MemAvailable` after this story (the `HostMemoryPressure` alert threshold is 1.5 GiB).

## Acceptance criteria
- **Given** the commits in both repositories, **then** within 5 minutes `flux get all -A` shows `apps-zugzwang` Ready, both OCIRepositories on the newest chart, both HelmReleases Ready, and the app release's `helm test` passed.
- **Given** the VPS, **when** `curl -H 'Host: zugzwang-theory.com' http://127.0.0.1:30080/api/health`, **then** `{"status":"ok"}`, and `/` returns the app's `index.html`. **When** the same is tried on the public IP's port 30080 from the laptop, **then** it is refused (P§5: nothing new reachable).
- **Given** a new push to `main` in this repository, **then** the new chart is running in the cluster within 15 minutes with no manual command, and compose is untouched.
- **Given** a pin to the previous chart version on the `zugzwang` OCIRepository, **then** the app rolls back within 5 minutes and the Postgres pod does not restart.
- **Given** a HelmRelease in this repository's overlay that targets another namespace (test commit on a branch rendered locally, or rehearsed on kind), **then** Flux refuses it with a permission error (the tenant lockdown).
- **Given** `secrets.sh` run twice, **then** the second run changes nothing. It prints the Secret names and key names only. A non-hex database password file is refused.
- **Given** `ss -ltn` and an external scan of the VPS, **then** nothing new is listening or reachable.
- The public site still runs on compose throughout, and its users notice nothing.

## Tasks
1. **In carnetdecuisine**: namespace and default deny; `GitRepository zugzwang`, `Kustomization apps-zugzwang` and its service account and RBAC; observability NetworkPolicies; `secrets.sh` (`GHCR_NAMESPACES`, `zugzwang-db`, `zugzwang-env`, validation); `docs/runbooks/secrets.md`; `k8s:check` renders the new Flux objects; the "Single points of failure" table; P§3.2 and P§10.
2. Here: `deploy/apps/zugzwang/`, `deploy/clusters/vps/zugzwang/`, and `task k8s:check` renders the VPS overlay.
3. On the VPS (operator): generate `zugzwang-db-password`, copy the Lichess token into `/root/k8s-secrets/`, push both repositories, run `secrets.sh`, then check through the tunnel (`task vps:flux -- get all -A` in carnetdecuisine).
4. Checks: health through the NodePort, the external scan, the tenant lockdown, rollback by pin, the Lichess failure injection on kind.
5. Runbook `docs/runbooks/zugzwang-rollback.md`. CLAUDE.md: a "Deployment / Production" note that the cluster stack exists and does not serve yet.

## Out of scope
- Moving users (K06-09). Backups (K06-06). Telemetry beyond the NetworkPolicy plumbing (K06-07).
- SOPS or any secret in git (P§9.2).
