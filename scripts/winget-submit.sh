#!/usr/bin/env bash
# Opens a pull request on microsoft/winget-pkgs with the manifests written
# by scripts/winget-manifests.sh, from the token owner's fork of it.
#
#   GH_TOKEN=<token> scripts/winget-submit.sh VERSION OUT
#
# The token (a classic one with the public_repo scope) belongs to the
# account that forked microsoft/winget-pkgs. Uses the REST API only.
set -euo pipefail

die() { echo "error: $*" >&2; exit 1; }

[[ $# -eq 2 ]] || die "usage: $0 VERSION OUT"
version=$1
out=$2
[[ -n ${GH_TOKEN:-} ]] || die "GH_TOKEN is not set"

id=RodrigoPrazim.PrzmTerm
path="manifests/r/RodrigoPrazim/PrzmTerm"
dir="$out/$path/$version"
[[ -d $dir ]] || die "no manifests in $dir: run scripts/winget-manifests.sh first"

upstream=microsoft/winget-pkgs
owner=$(gh api user --jq .login)
fork="$owner/winget-pkgs"
gh api "repos/$fork" --jq .full_name >/dev/null 2>&1 \
  || die "$owner has no fork of $upstream: fork it on GitHub first"

# A new package or a new version of it: the title winget-pkgs expects.
if gh api "repos/$upstream/contents/$path/$version" >/dev/null 2>&1; then
  die "$upstream already has $id $version"
elif gh api "repos/$upstream/contents/$path" >/dev/null 2>&1; then
  title="New version: $id version $version"
else
  title="New package: $id version $version"
fi

# A branch for this version on the fork, at upstream's master as it is:
# the fork shares upstream's commits, so its own master is never synced.
# Syncing it carried upstream's workflow changes, which a token needs the
# `workflow` scope for, and that would let it change any of the owner's
# workflows.
base=$(gh api "repos/$upstream/git/ref/heads/master" --jq .object.sha)
branch="$id-$version"
gh api -X POST "repos/$fork/git/refs" -f ref="refs/heads/$branch" -f sha="$base" >/dev/null

for file in "$dir"/*.yaml; do
  name=$(basename "$file")
  gh api -X PUT "repos/$fork/contents/$path/$version/$name" \
    -f message="$title" \
    -f branch="$branch" \
    -f content="$(base64 -w0 "$file")" >/dev/null
done

gh api -X POST "repos/$upstream/pulls" \
  -f title="$title" \
  -f head="$owner:$branch" \
  -f base=master \
  -f body="Manifests for [PrzmTerm](https://github.com/rodrigoprazim/przmterm) $version, written by its release workflow from the release's Windows Installer package." \
  --jq .html_url
