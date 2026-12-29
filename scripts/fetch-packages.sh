#!/usr/bin/env bash
# Waits for the two "packages" jobs of this workflow run and puts what they built
# into dist/tauri. For verify.yml: a job that needs them would start only after
# them, and this one can prepare the runner meanwhile. The checks wait for the
# file `ready` or `failed` in dist/ (Wait-ForPackages in installer-check.ps1).
set -euo pipefail

run="repos/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID"
trap 'mkdir -p dist; [[ -e dist/ready ]] || touch dist/failed' EXIT

while true; do
  # Called by release.yml, the jobs have "verify / " before their names. A
  # request that fails counts as "not yet"; the timeout of the step ends that.
  states=$(gh api "$run/attempts/$GITHUB_RUN_ATTEMPT/jobs?per_page=100" --jq '
    .jobs[] | select(.name | test("(^|/ )packages \\(")) | .conclusion // "running"' | tr -d '\r') || states=
  if grep -qvE '^(success|running|)$' <<<"$states"; then
    echo "::error::The packages were not built, so there is nothing to check."
    exit 1
  fi
  if [[ $(grep -c '^success$' <<<"$states") == 2 ]]; then break; fi
  sleep 10
done

gh run download "$GITHUB_RUN_ID" --repo "$GITHUB_REPOSITORY" --pattern 'package-*' --dir "$RUNNER_TEMP/packages"
mkdir -p dist/tauri
mv "$RUNNER_TEMP"/packages/*/*.exe dist/tauri/
ls -l dist/tauri
touch dist/ready
