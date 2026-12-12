# Verify an external qrate release

## Release identity

{{#include ../../docs/specification.md:external-qrate-release-identity}}

Before checkout, compare the tag's target with the full commit ID in the
publisher's authenticated release record. A tag can be moved. Matching a
trusted SHA-256 pin gives computational assurance that the tracked tree is the
same, under SHA-256's security assumptions.

Use `qlirgo metadata` to read the manifest's version label. The SHA-256
`input_id` from `qlirgo build --format=json` covers the manifest and declared
roots.

## Tag signatures

{{#include ../../docs/specification.md:external-qrate-tag-signatures}}

Obtain and trust the publisher's verification key through an authenticated
channel. A verified tag signature establishes approval by the holder of
that key. [Git tag verification](https://git-scm.com/docs/git-verify-tag)

## Verify the pinned example

[Qleisli/example v0.1.0](https://github.com/Qleisli/example/tree/v0.1.0) is a
Git-backed qrate at the root of the repository. Its published annotated tag
is unsigned. The pinned commit covers `.github/workflows/ci.yml` as part of
the tracked tree.

With qlirgo and the [matching native checker](installation.md#select-the-native-checker)
installed, fetch the tag into a fresh SHA-256 repository. The commands check
the object format, commit and signature status before reading the qrate version
and building it.

```sh
(
  set -eu
  checkout_dir=$(mktemp -d)
  tag=refs/tags/v0.1.0
  expected_commit=8b176bc06de450383d666fc109b6ae024643430d4edc694d22bbd562eb5a96ad

  git init --quiet --object-format=sha256 "$checkout_dir"
  cd "$checkout_dir"
  git -c protocol.version=2 fetch --no-tags --depth=1 \
    https://github.com/Qleisli/example.git "$tag:$tag"
  test "$(git rev-parse --show-object-format=storage)" = sha256
  test "$(git rev-parse --verify "${tag}^{commit}")" = "$expected_commit"
  test "$(git cat-file -t "$tag")" = tag

  signature=$(git for-each-ref --format='%(contents:signature)' "$tag")
  if [ -n "$signature" ]; then
    git verify-tag "$tag"
  else
    printf '%s\n' 'Tag signature is unsigned.'
  fi

  git checkout --detach "$expected_commit"
  qlirgo metadata --format=json
  qlirgo build --format=json
)
```

qlirgo reports package `example` at version `0.1.0`. The
[CI regression](https://github.com/MGYamada/qlirgo/blob/main/scripts/verify_example_version.py)
also verifies version edits, fresh-clone build reproducibility, a moved tag,
a SHA-1 control and SSH tag signature checks.
