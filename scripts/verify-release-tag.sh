#!/usr/bin/env bash
set -euo pipefail

tag=$1
ref=$2
expected=$3
repository=$4

if [[ "$ref" != "refs/tags/$tag" ]]; then
  echo "Release tag does not match the pushed tag" >&2
  exit 1
fi
tag_object="$(git rev-parse --verify "refs/tags/$tag")"
if [[ "$(git cat-file -t "$tag_object")" != "tag" ]]; then
  echo "Release requires an annotated, signed tag" >&2
  exit 1
fi
tagged_commit="$(git rev-parse "refs/tags/$tag^{}")"
expected_commit="$(git rev-parse "$expected^{commit}")"
if [[ "$tagged_commit" != "$expected_commit" ]]; then
  echo "Release tag does not point to the build commit" >&2
  exit 1
fi
verified="$(gh api "repos/$repository/git/tags/$tag_object" --jq .verification.verified)"
if [[ "$verified" != "true" ]]; then
  echo "GitHub has not verified the tag signature" >&2
  exit 1
fi
