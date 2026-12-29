# Changelog

All notable changes to this crate are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this crate adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `bundled::FontStore::font` returns a single font by its index in the book.

### Changed

- The bundled compiler no longer reads every font installed on the system before
  it starts. It lists them, and reads a font file when a document first uses it.
  `bundled::FontStore::fonts` still returns every font, and reads them all.

## [0.4.0] - 2026-12-05

### Changed

- **Breaking:** `template::prepare_template` takes a fourth argument,
  `extra_dirs: &[PathBuf]`. A bare template name is looked up in `extra_dirs`
  in order, ahead of the built-in template directory; the first match wins and
  reports `in_templates_dir == false`. Path-style specs ignore `extra_dirs`,
  and passing `&[]` keeps the previous behaviour. The "template not found"
  error now lists every searched directory. Missing entries in `extra_dirs`
  are skipped.

## [0.3.0] - 2026-12-02

### Added

- `template::CoverMeta` now derives `Serialize`/`Deserialize` (every field is
  optional on the wire) and gains `features`, `applications`, `approvers`,
  `revision_history`, `abstract_text` (front matter key `abstract`),
  `index_terms`, `bibliography`, `logo` and `style`, with the types
  `Approver`, `RevisionEntry` and `StyleOverrides`.
- `template::AuthorField` (`Single` / `SimpleList` / `Detailed`) and
  `AuthorInfo`.
- `template::has_rest_sink` and `template::render_preamble_for_template`.
- `PdfWarningCode::TemplateNoRest` (diagnostic `W_DOC_007`): the template's
  `conf` has no `..rest` sink, so newer front matter keys are ignored.
- Shared components in the built-in `default.typ` (`approval-table`,
  `revision-history-table`, `author-block`, `features-list`, `abstract-block`,
  `index-terms-block`, `param-table-style`); `report.typ` and `spec.typ` use
  them and show every extended key. All three `conf` functions accept the new
  parameters and a `..rest` sink.

- New built-in template `design.typ` (`BuiltinTemplate::Design`) for design
  documents: cover with a document-info table and approval boxes (prepared /
  checked / approved), the revision history right after the cover, a header
  with document id, title and page N / M, a version / date footer and
  1.1.1.1 heading numbering.
- New built-in template `datasheet.typ` (`BuiltinTemplate::Datasheet`): a
  single-column cover with the product name, subtitle, Features and
  Applications side by side and a Description, a two-column sans body, tables
  that span both columns (header row grey, striped rows; tables of more than
  24 rows stay in the column flow so they can break across pages), a header
  with the document id and "page N / M", a copyright / date footer and the
  revision history and approvals on a last page.
- New built-in template `paper.typ` (`BuiltinTemplate::Paper`): IEEE-style two
  columns (12pt gutter, serif 10pt) with a full-width centred title, a 3-per-row
  author grid, an italic abstract and index terms. `lang: "en"` gives centred
  upper-case Roman-numeral headings, italic `A.` sub-headings, "Fig. 1" and
  "TABLE I" captions (table caption above); other languages keep numbered
  headings and Japanese labels.

### Changed

- `report.typ`: the running header shows the document id, tables always get a
  grey header row and striped rows, and figure captions read "**Fig. N.**"
  followed by the caption in italics.
- **Breaking:** `CoverMeta::author` is `Option<AuthorField>` instead of
  `Option<String>` (`"name".into()` still works).
- `render_preamble` always passes the extended keys, as `none` when unset.
- `CoverMeta::restrict_to_template` keeps every field for a template whose
  `conf` has a `..rest` sink; other templates are filtered as before and the
  pipeline reports `TemplateNoRest`.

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
