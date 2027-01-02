#!/bin/sh
# Prints the version of a chart build: 0.0.0-<UTC yyyymmddhhmmss> (K06-02, a copy of
# carnetdecuisine's scripts/chart-version.sh, PLATFORM.md §3).
# A prerelease of 0.0.0, so versions sort by build time and the OCIRepository's
# `semver: ">=0.0.0-0"` picks the newest. Shared by `task chart:package` and CI
# (.github/workflows/ci.yml); appVersion (the image tag) is passed separately.
set -eu
printf '0.0.0-%s\n' "$(date -u +%Y%m%d%H%M%S)"
