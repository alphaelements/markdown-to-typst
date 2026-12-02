# Samples

One sample Markdown document per built-in template (`report`, `design`,
`datasheet`, `paper`). Each sets every extended front matter key and embeds
`circuit.aelm`, a voltage divider.

- `circuit.svg` is `aelm render circuit.aelm -o circuit.svg`. Typst cannot read
  `.aelm`, so an application converts the reference first: the tests in
  `tests/e2e_p4.rs` rewrite `](circuit.aelm)` to `](circuit.svg)` in a
  `pre_process` hook.
- `golden/*-golden.pdf` are for visual inspection only; nothing compares them.
  Regenerate after a template change with
  `cargo test --test e2e_p4 -- --ignored regenerate_golden_pdfs`.
