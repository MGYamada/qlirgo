# Source edit conformance

The [Qleisli v1 vectors](https://github.com/MGYamada/Qleisli/blob/212def04f6ca16d872c678201ef6f6595f7e1b0e/tests/fixtures/source_edit_v1/cases.json)
are copied byte for byte from the upstream source-edit contract change.
Their SHA-256 is `df79197cd0f45245b1431d6bc31b0ad70a65314f77b74be6e6e6e64c8e186c2c`.
Run `cargo test --frozen --test lint_review -- repairs::` with the
matching native checker. The tests exercise both the byte protocol
and the end-to-end checked repairs.
