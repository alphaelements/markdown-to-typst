# Changelog

All notable changes to this crate are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this crate adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-02

### Added

- `types::FontData` and `PipelineConfig::extra_fonts`: font files supplied by
  the caller (for example a bundled Japanese font) that a `bundled-typst`
  build compiles with, on top of the system and embedded fonts. The external
  Typst CLI ignores them.
- `bundled::font_store_with_extra`, `bundled::font_families_with_extra` and
  `bundled::compile_pdf_with_fonts`: the font store with extra fonts, and a
  compile that takes an explicit store. `font_store()` is unchanged.
- `template::detect_fonts_with_extra`: `detect_fonts` that also counts the
  extra fonts.
- `template::FontOverride`, `FontSelection::with_override` and
  `PipelineConfig::font_override`: let the caller replace the detected sans
  and serif families in the generated `conf.with(...)` call.
- `template::detect_font_families_with_extra`: every family Typst can see,
  for checking that a requested family is installed.

## [0.1.0] - 2026-12-01

Initial release, extracted from the PDF export of
[handoff-mcp](https://github.com/alphaelements/handoff-mcp).

### Added

- `convert::markdown_to_typst`: converts a Markdown body to Typst markup. Text
  is escaped; emphasis, links, lists and tables use Typst's function form; code
  is emitted as `#raw` string literals; `typst` fenced blocks pass through
  verbatim; images are checked against the project root. Problems are returned
  as structured `PdfWarning`s instead of aborting the conversion.
- `ConvertOptions::pre_process`: a callback that rewrites the Markdown before
  conversion. YAML frontmatter and section numbers in ATX headings are removed
  by default.
- `pipeline::Pipeline`: Markdown (or a bundle of documents) to PDF in one call,
  with `export_pdf` and `export_bundle` (shared cover and table of contents,
  page-break styles, running header and footer).
- `template`: three built-in templates (`default`, `report`, `spec`) written to
  a caller-chosen directory on first use and never overwritten afterwards, plus
  name-or-path template selection and cover metadata (`CoverMeta`).
- `mermaid`: Mermaid blocks are rendered to SVG with `mmdc` when it is
  installed and stay code blocks (with a warning) otherwise.
- `deps`: detection and version checks for the Typst CLI, `mmdc` and a headless
  Chrome. Each binary can be pinned with `M2T_TYPST_BIN`, `M2T_MMDC_BIN` or
  `M2T_CHROME_BIN`; the earlier `HANDOFF_*` names are still read as a fallback.
- Cargo feature `bundled-typst` (off by default): compiles the Typst compiler
  into the binary so PDFs are built in-process without a `typst` CLI. Adds the
  `bundled` module (`compile_pdf`, `font_store`).
- Typst labels `m2t-running-header`, `m2t-running-footer` and `m2t-doc-section`
  on the elements of a bundle PDF, for inspection with `typst query`.

### Notes

- `PdfWarningCode::OutputNotGitignored` serializes as `exports_not_gitignored`,
  the name it had before extraction, so existing consumers keep matching it.
