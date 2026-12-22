#!/usr/bin/env bash
# Check each independent workspace against the same release policy.
set -euo pipefail
test "$#" -gt 0
tool="$(mktemp -d "$RUNNER_TEMP/cargo-deny.XXXXXXXX")"
release=0.22.2
package="cargo-deny-$release-x86_64-unknown-linux-musl"
digest=9f831cfb5d03a5093c0810091a7bd3b5e4724a1288cbe5718d8ce8cef2590adf
archive="$tool/$package.tar.gz"
curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
  --retry 3 --max-time 120 --output "$archive" \
  "https://github.com/EmbarkStudios/cargo-deny/releases/download/$release/$package.tar.gz"
printf '%s  %s\n' "$digest" "$archive" | sha256sum -c -
tar -xOzf "$archive" "$package/cargo-deny" > "$tool/cargo-deny"
chmod +x "$tool/cargo-deny"
for manifest in "$@"; do
  "$tool/cargo-deny" --manifest-path "$PWD/$manifest" \
    --config "$PWD/deny.toml" --all-features --locked \
    check advisories licenses sources
done
