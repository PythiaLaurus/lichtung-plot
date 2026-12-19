# pdf-writer 0.16.0

Private source from <https://crates.io/crates/pdf-writer/0.16.0> by Laurenz
and Martin Haug. Original archive SHA-256:
`4ebae694e2aa3805ba367e04697e9b41ebe8954ef86ae32b69534f4829899f3d`.
The upstream MIT and Apache-2.0 license files are included unchanged.

Local modifications:

- Embed the library under `output::pdf::writer` with its root in `writer.rs`.
  Adjust crate-relative paths. Omit upstream test modules, test macros and the
  crate introduction. Keep remaining standalone examples as documentation.
  Preserve upstream formatting and isolate upstream lint conventions.
- Pass the borrowed byte slice directly in Stream::drop to avoid ambiguous
  AsRef implementations from other dependencies.
- In `object.rs` and `buf.rs`, add a binary64 number primitive using fixed
  decimal syntax and track real limits at the same precision. The device
  validates numbers before using this primitive in arrays and operands.

When upgrading, check for upstream binary64 support and verify page geometry,
clipping and transformations with independent PDF readers.
