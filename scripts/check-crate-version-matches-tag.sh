#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# The crates' version must be the number in the stack tag.
#
# README and docker/README both promise it: "From 0.2.13 the crate version is the same
# number, so service-info matches the image." Every service answers
# env!("CARGO_PKG_VERSION") in its GA4GH service-info, so when the crates lag, each
# service tells callers a release it is not.
#
# It lagged twice without anything noticing: ga4gh-infra-v0.2.18 and the first cut of
# v0.2.19 both shipped crates at 0.2.17, so the published v0.2.18 images have been
# announcing 0.2.17 since 2026-12-27.
#
#   scripts/check-crate-version-matches-tag.sh                 # against the tag on HEAD
#   scripts/check-crate-version-matches-tag.sh ga4gh-infra-v0.2.19
#
# Exit 1 when they disagree, when a crate disagrees with its siblings, or when a tag
# was asked for and does not parse.
set -euo pipefail
cd "$(dirname "$0")/.."

tag="${1:-}"
if [ -z "$tag" ]; then
  tag="$(git tag --points-at HEAD | grep -E '^ga4gh-infra-v' | head -1 || true)"
fi

# With no tag there is nothing to compare against -- but "nothing to compare, so pass"
# is how the mismatch survived two releases. The crates agreeing with each other is
# checkable on any commit, so that part always runs; only the comparison with the tag
# waits for a tag.
want=""
if [ -n "$tag" ]; then
  want="${tag#ga4gh-infra-v}"
  if ! printf '%s' "$want" | grep -qE '^[0-9]+\.[0-9]+\.[0-9]+$'; then
    echo "check-crate-version: '$tag' is not ga4gh-infra-vMAJOR.MINOR.PATCH" >&2
    exit 1
  fi
fi

bad=0
# Every crate, not just one: a partial bump is how a workspace ends up disagreeing
# with itself, and only some services would then answer the right number.
versions="$(grep -rhE '^version = "[0-9]+\.[0-9]+\.[0-9]+"' --include=Cargo.toml crates tests \
  | sed -E 's/^version = "(.*)"$/\1/' | sort -u)"
count="$(printf '%s\n' "$versions" | grep -c . || true)"
if [ "$count" -eq 0 ]; then
  echo "check-crate-version: WRONG found no crate versions at all -- this check is looking in the wrong place" >&2
  exit 1
fi
if [ "$count" -gt 1 ]; then
  echo "check-crate-version: WRONG the crates disagree with each other: $(printf '%s' "$versions" | tr '\n' ' ')" >&2
  bad=1
fi
if [ -n "$want" ] && ! printf '%s\n' "$versions" | grep -qx "$want"; then
  echo "check-crate-version: WRONG $tag wants $want, the crates say $(printf '%s' "$versions" | tr '\n' ' ')" >&2
  echo "  Every service answers CARGO_PKG_VERSION in its service-info, so it would name the wrong release." >&2
  bad=1
fi

if [ "$bad" -ne 0 ]; then
  exit 1
fi
if [ -n "$want" ]; then
  echo "check-crate-version: ok crates and $tag both say $want"
else
  echo "check-crate-version: ok the crates all say $(printf '%s' "$versions" | tr -d '\n'); no ga4gh-infra-v* tag here to compare with"
fi
