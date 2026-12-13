#!/usr/bin/env bash

checkout_release() {
  set -euo pipefail
  # Bash 3.2 on macOS can continue after a failed [[ ... ]] under set -e.
  [[ "$RELEASE_SHA" =~ ^[0-9a-f]{40}$ ]] || exit 1
  git fetch --no-tags "$RUNNER_TEMP/release-input/release.bundle" HEAD
  fetched=$(git rev-parse --verify FETCH_HEAD)
  [[ "$fetched" == "$RELEASE_SHA" ]] || exit 1
  git checkout --detach "$RELEASE_SHA"
  head=$(git rev-parse --verify HEAD)
  [[ "$head" == "$RELEASE_SHA" ]] || exit 1
}

checkout_release
