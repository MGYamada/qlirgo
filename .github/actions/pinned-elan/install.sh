#!/usr/bin/env bash
set -euo pipefail

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)
    target=x86_64-unknown-linux-gnu
    digest=797beeb1244d07a6887942f85b32b5c03339c5a69adbb24ffa6ca747eb6bd5e4
    verify=(sha256sum -c -)
    ;;
  Darwin-x86_64)
    target=x86_64-apple-darwin
    digest=bc2d0b6e303237480fe03080469f758748775a3f84d84c979e6ecce0517f425e
    verify=(shasum -a 256 -c -)
    ;;
  Darwin-arm64)
    target=aarch64-apple-darwin
    digest=168e74a381e01c4d6d322f04dc72ab08fec416cbfb3aaa7805f209231f61acf6
    verify=(shasum -a 256 -c -)
    ;;
  *) echo "Unsupported elan host" >&2; exit 1 ;;
esac
toolchain=$(cat "$1")
[[ "$toolchain" =~ ^leanprover/lean4:v[0-9]+\.[0-9]+\.[0-9]+$ ]]
dir=$(mktemp -d "$RUNNER_TEMP/elan.XXXXXXXX")
archive="$dir/elan.tar.gz"
curl --disable --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
  --retry 3 --max-time 120 --output "$archive" \
  "https://github.com/leanprover/elan/releases/download/v4.5.0/elan-$target.tar.gz"
printf '%s  %s\n' "$digest" "$archive" | "${verify[@]}"
tar -xzf "$archive" -C "$dir" elan-init
"$dir/elan-init" -y --no-modify-path --default-toolchain none
echo "$HOME/.elan/bin" >> "$GITHUB_PATH"
"$HOME/.elan/bin/elan" toolchain install "$toolchain"
