#!/usr/bin/env bash
# Obtain the published Qleisli inputs for a specific registry-resolved compiler.
set -euo pipefail

source_root=$1
lockfile=$2
output=$3
target=$4
action_dir=$(cd "$(dirname "$0")" && pwd -P)
version=$(python3 -c 'import sys, tomllib; print(tomllib.load(open(sys.argv[1], "rb"))["package"]["version"])' \
  "$source_root/Cargo.toml")
case "$version" in
    0.3.0|0.3.1) ;;
    *) echo 'No supported published Qleisli version' >&2; exit 1 ;;
esac
tag=v$version
upstream=$(mktemp -d "$RUNNER_TEMP/qleisli-published.XXXXXX")
gh release view "$tag" -R MGYamada/Qleisli --json isDraft,isPrerelease,tagName \
  | jq -e --arg tag "$tag" '.tagName == $tag and (.isDraft or .isPrerelease | not)'
commit=$(gh api "repos/MGYamada/Qleisli/commits/$tag" --jq .sha)
assets=(-p "qleisli-$version.crate")
if [[ "$target" != source ]]; then
    assets+=(-p SHA256SUMS -p "qleisli-kernel-$version-$target.tar.gz")
fi
gh release download "$tag" -R MGYamada/Qleisli "${assets[@]}" -D "$upstream"
python3 "$action_dir/verify.py" "$source_root" "$upstream" "$lockfile" "$output" "$commit" "$target"
