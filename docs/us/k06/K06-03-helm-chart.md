# K06-03: Helm chart: backend, frontend, route, NetworkPolicies

Status: to do. Depends on: K06-01 (images), K06-02 (to publish; local work can start before). Decisions: D2, D3. Refs: K01 and P§3.2 K01 (security baseline, kind), P§5, carnet `deploy/charts/carnetdecuisine`.

**Cluster for testing**: carnetdecuisine's kind cluster is in use by the K05 work. Start the cluster part of this story once K05 releases it, or use `task k3s:dryrun` in `~/carnetdecuisine` after agreeing on it with whoever runs K05. Chart writing and `task k8s:check` need no cluster and can start earlier.

## Story
**As** the operator,
**I want** one chart that describes how Zugzwang runs, with the platform's security baseline and a NetworkPolicy per component,
**so that** Flux can run it on the VPS exactly as it ran on kind, and each pod can do only its job.

## Rules
- **Chart** `deploy/charts/zugzwang` in this repository, modelled on `deploy/charts/carnetdecuisine`: `values.yaml`, a strict `values.schema.json` (`additionalProperties: false`, no free-form env map, so a secret can only arrive through a named existing Secret), `templates/`, `templates/tests/`, and `ci/` negative tests (e.g. an inline password is rejected).
- **Layout (D3, recommended B)**: `app.enabled` (backend, frontend, route) and `postgres.enabled` (K06-04: StatefulSet, backup CronJob) switch independently, so the same chart can be released twice (`zugzwang-db`, `zugzwang`). With both on (kind, quick tests), it still works as one release.
- **Images**: `backend.image` and `frontend.image`, each with `repository`, `tag` (defaults to `appVersion`), `digest` (written by CI, empty in git, rendered as `repository:tag@digest`), `pullPolicy: IfNotPresent`. `imagePullSecrets` set by the VPS overlay (`ghcr-pull`, D5). Pod label `zugzwang/image-digest` (first 12 hex characters) and an annotation with the full digest, like carnet's.
- **Backend Deployment**:
  - `replicas: 1` by default (the application keeps no in-process state, so 2 is possible later). `RollingUpdate` with `maxSurge: 1`, `maxUnavailable: 0`. `revisionHistoryLimit: 3`.
  - env: `PORT=3000`, `LOG_FORMAT=json`, `RUST_LOG` from values (default `info`), `POSTGRES_PASSWORD` from `secretKeyRef` (`existingSecret.database`, key `password`), then `ZUGZWANG_DATABASE_URL=postgres://zugzwang:$(POSTGRES_PASSWORD)@<postgres service>:5432/zugzwang`. Kubernetes expands `$(VAR)` from earlier entries, which is why D14's password is hex. `LICHESS_API_TOKEN` from `existingSecret.env` (optional: without it, the explorer proxy calls Lichess anonymously, as today). `OTEL_RESOURCE_ATTRIBUTES=oci.manifest.digest=…` when a digest is set, for later (D13).
  - Probes: startup `/healthz` (period 2 s, up to 60 s), readiness `/readyz` (period 5 s), liveness `/healthz` (period 20 s, 6 failures). `preStop` sleep 5 s so Traefik drops the endpoint before SIGTERM. `terminationGracePeriodSeconds: 35`.
  - Resources: requests `cpu: 50m`, `memory: 48Mi`; limit `memory: 256Mi` (a large PGN import parses in memory: measure on kind with the biggest real PGN and adjust). No CPU limit (P§5 and OBS§7.4: requests only).
- **Frontend Deployment**: `nginx-unprivileged` on 8080, `replicas: 1`, the same rollout strategy, probes on `/healthz`, requests `cpu: 10m`, `memory: 16Mi`, limit `memory: 64Mi`.
- **Security baseline for every pod** (P§5, the platform's `restricted`): `runAsNonRoot`, numeric `runAsUser` and `runAsGroup` (10001 for the backend, 101 for the frontend), `fsGroup`, `seccompProfile: RuntimeDefault`, `allowPrivilegeEscalation: false`, `capabilities.drop: [ALL]`, `readOnlyRootFilesystem: true` with an `emptyDir` on `/tmp` (with a `sizeLimit`), `automountServiceAccountToken: false`, `enableServiceLinks: false`.
- **Services**: `zugzwang-backend` (3000), `zugzwang-frontend` (8080), ClusterIP.
- **HTTPRoute** on the shared Gateway `web` (`kube-system/web` on k3s, `traefik/web` on kind, overlay value), hostnames from values (`zugzwang-theory.com` on the VPS):
  - `PathPrefix /api` to `zugzwang-backend`.
  - `PathPrefix /` to `zugzwang-frontend`.
  - The backend's `/healthz` and `/readyz` are not reachable from outside, because only `/api` is routed to the backend. A request for `/healthz` lands on the frontend's nginx, which is harmless. The public health check is `/api/health`.
  - No security-header filters yet: host nginx keeps adding them until K07, which moves them to Traefik middlewares for both sites.
  - Request body limit: PGN and bundle imports can be large. Measure the largest real import and set the Traefik limit in K07. Host nginx keeps its `client_max_body_size` until then, so check it in K06-08.
- **NetworkPolicies** (the namespace denies everything by default, K06-05). One per component, each named after it:

  | Pod | Ingress allowed | Egress allowed |
  |---|---|---|
  | frontend | Traefik (`kube-system`, `app.kubernetes.io/name: traefik`) on 8080; the chart's test pod | none |
  | backend | Traefik on 3000; the chart's test pod | DNS (CoreDNS, 53 UDP and TCP); Postgres pod on 5432; TCP 443 to `0.0.0.0/0` except the cluster CIDRs (`explorer.lichess.ovh` has no stable IP range; same pattern as carnet's Google APIs); OTLP to `observability:4318` **only when `networkPolicy.otlp.enabled`** (off, D13) |
  | postgres (K06-04) | backend and the backup Job on 5432; Prometheus (`observability`, `app.kubernetes.io/name: prometheus`) on the exporter port | none |
  | backup Job (K06-06) | none | DNS; Postgres on 5432 |
  | helm test | none | DNS; backend 3000; frontend 8080 |

  `kubectl exec` and `port-forward`, used by the migration (K06-08), go through the kubelet, not the pod network, so no policy is needed for them. Kubelet probes passed on kind without a rule (P§3.2 K01). Check the same on k3s's kube-router in K06-05.
- **helm test** (`templates/tests/`): a pod (restricted, with its own NetworkPolicy) that checks `frontend:8080/` returns the app's `index.html`, and that `backend:3000/readyz` is 200. Enabled in the HelmRelease (`test.enable: true`), so a broken release is caught by Flux's remediation.
- **Values for kind** (`deploy/clusters/kind/` or `ci/kind-values.yaml`): images from the local registry `localhost:5001`, Gateway `traefik/web`, kind's CIDRs, host `zugzwang.localhost`.
- **`task k8s:check`** in this repository: `helm lint`, `helm template` with the kind and VPS values, kubeconform (`-strict`) with schemas for Gateway API v1.7.1 and the Flux CRDs (generated like carnet's `task k8s:schemas`; the tool images are pinned by digest, copied from carnet's Taskfile), the `ci/` negative tests (each must fail), and a render of the VPS overlay with a fake digest (the schema accepts only `sha256:<64 hex>`).
- **Test on kind**: `task kind:zugzwang` builds both images, pushes them to carnet's local registry, and installs the chart with Postgres (K06-04) into a `zugzwang` namespace on carnetdecuisine's kind cluster (same namespace labels and default deny as the VPS). The operator runs `task kind:up` in `~/carnetdecuisine` first. This repository does not copy the kind setup.

## Acceptance criteria
- **Given** the chart on kind with the restricted namespace and default deny, **then** all pods start with no Pod Security warning, `helm test` passes, and `http://zugzwang.localhost:8080/` shows the app through Traefik.
- **Given** the app on kind, **when** the operator registers, builds a repertoire, drills it and opens the explorer on a **phone-sized viewport** (CLAUDE.md: mobile-first), **then** everything works: Stockfish loads (`application/wasm`), the explorer proxy reaches Lichess, and the SPA fallback serves deep links.
- **Given** the NetworkPolicies, **when** a test pod in another namespace tries the backend, the frontend and Postgres, **then** all three refuse. **When** the backend tries `https://example.com` it succeeds (443 egress), and when it tries another in-cluster service on any port, it fails.
- **Given** a values file with an inline secret or an unknown key, **then** `helm template` fails on the schema.
- **Given** a new chart version with only the backend digest changed, **then** only the backend pod rolls, and it rolls with no failed request (`maxUnavailable: 0`, readiness, preStop).
- `task k8s:check` passes in CI (K06-02).

## Tasks
1. `deploy/charts/zugzwang`: Chart, values, schema, helpers (labels, image reference with digest, security contexts), backend and frontend Deployments and Services, HTTPRoute, NetworkPolicies, helm test, `ci/` negative tests.
2. Taskfile: `k8s:schemas`, `k8s:check`, `kind:zugzwang` (build, push to `localhost:5001`, install).
3. Test on kind: functional run on a phone viewport, NetworkPolicy checks, rollout with no failed request (a `curl` loop during an upgrade).
4. Measure memory at idle and during a large PGN import; set requests and limits; record them for P§6.
5. CLAUDE.md: the chart and how to run it on kind.

## Out of scope
- Postgres and backups (K06-04, K06-06), even though they live in this chart.
- TLS, redirects, security headers in the cluster (K07).
- Horizontal scaling, PodDisruptionBudgets (single node: a PDB blocks node drains without buying availability).
