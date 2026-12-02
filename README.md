# markdown-to-typst

Convert Markdown documents to [Typst](https://typst.app) markup, with optional
in-process PDF compilation.

The converter turns a Markdown body into Typst markup that is safe to embed in
a template: text is escaped, tables, lists and code blocks use Typst's function
form, images are checked against a project root, and every non-fatal problem
is reported as a structured warning instead of aborting the conversion.

## Usage

Convert a Markdown body to Typst markup:

```rust
use std::path::Path;

use markdown_to_typst::convert::{markdown_to_typst, ConvertOptions};

let mut options = ConvertOptions::new(Path::new("."));
let result = markdown_to_typst("# Title\n\nSome *emphasis*.\n", &mut options);

assert!(result.typst.starts_with("= Title"));
assert!(result.warnings.is_empty());
```

`ConvertOptions::pre_process` takes a callback that rewrites the Markdown
before it is converted, for stripping application-specific metadata:

```rust
use std::path::Path;

use markdown_to_typst::convert::{markdown_to_typst, ConvertOptions};

let mut options = ConvertOptions::new(Path::new("."));
options.pre_process = Some(Box::new(|markdown| markdown.replace("DRAFT ", "")));
let result = markdown_to_typst("DRAFT text\n", &mut options);

assert!(!result.typst.contains("DRAFT"));
```

A leading YAML frontmatter block and section numbers in ATX headings
(`## 3.1 Design`) are always removed.

## Markdown to PDF

`pipeline::Pipeline` runs the whole export: it finds Typst, resolves a
template (the built-in ones are written to `template_dir` on first use),
pre-renders Mermaid diagrams when `mmdc` is installed, converts the Markdown,
writes `<slug>.typ` and compiles `<slug>.pdf`.

### Single document

```rust,no_run
use std::path::Path;

use markdown_to_typst::pipeline::{Pipeline, PipelineConfig};
use markdown_to_typst::template::CoverMeta;

let root = Path::new("/project");
let templates = root.join("templates");
let build = root.join("build");

let mut config = PipelineConfig::new(root, &templates, &build, &build);
config.meta = CoverMeta {
    title: "My document".into(),
    author: Some("A. Author".into()),
    ..CoverMeta::default()
};

let outcome = Pipeline::new(config).export_pdf("# Hello\n\nSome text.\n", "hello")?;
println!("{}", outcome.pdf_path.display());
for warning in &outcome.warnings {
    // Non-fatal problems: a missing image, an unrenderable Mermaid block, ...
    eprintln!("{:?}: {}", warning.code, warning.message);
}
# Ok::<(), anyhow::Error>(())
```

`template_dir`, `cache_dir` and `output_dir` must live below `project_root`:
Typst is run with `--root <project_root>` and the generated file refers to the
template, images and Mermaid SVGs by root-absolute paths.

### Bundle of documents

`Pipeline::export_bundle` merges several documents into one PDF with a shared
cover, one table of contents and a running header and footer.

```rust,no_run
use std::path::Path;

use markdown_to_typst::bundle_layout::{HeaderOptions, PageBreakStyle};
use markdown_to_typst::pipeline::{BundleEntry, Pipeline, PipelineConfig};
use markdown_to_typst::template::CoverMeta;

let root = Path::new("/project");
let templates = root.join("templates");
let build = root.join("build");

let mut config = PipelineConfig::new(root, &templates, &build, &build);
config.meta = CoverMeta { title: "Handbook".into(), ..CoverMeta::default() };

let entries = [
    BundleEntry { title: "Introduction", level: 1, markdown: "# Introduction\n\nHello.\n" },
    BundleEntry { title: "Setup", level: 1, markdown: "## Steps\n\n1. Install\n2. Run\n" },
];

let outcome = Pipeline::new(config).export_bundle(
    &entries,
    "handbook",
    PageBreakStyle::Break,          // or Section / Continuous
    Some(HeaderOptions::default()), // `None` keeps the template's own header
)?;
println!("{}", outcome.pdf_path.display());
# Ok::<(), anyhow::Error>(())
```

Each entry becomes a heading at its `level` (use deeper levels for a document
tree); its own headings sit below it.

### Pre-process callback

`PipelineConfig::pre_process` rewrites every Markdown source before it is
converted (once per document in a bundle), so an application can strip its own
metadata or inject Typst passthrough blocks:

```rust,no_run
use std::path::Path;

use markdown_to_typst::pipeline::{Pipeline, PipelineConfig};

let root = Path::new("/project");
let templates = root.join("templates");
let build = root.join("build");

let mut config = PipelineConfig::new(root, &templates, &build, &build);
config.pre_process = Some(Box::new(|markdown| markdown.replace("DRAFT ", "")));

Pipeline::new(config).export_pdf("DRAFT text\n", "draft")?;
# Ok::<(), anyhow::Error>(())
```

The callback may borrow from its surroundings and is `FnMut`. The crate only
knows the generic steps (frontmatter and heading-number removal); what the
callback returns is converted as is.

## Templates

Six templates are built in: `default` (cover, table of contents, running
header, page numbers), `report` (serif body, logo on the cover, document id in
the header, striped tables, bold "Fig. N" captions, a new page per chapter),
`spec` (document-info table on the cover, deeper heading numbering) and
`design` (document-info table and three approval boxes on the cover, revision
history before the contents, document id / title / page N of M header, version
and date footer, headings numbered 1.1.1.1), `datasheet` (single-column cover
with Features and Applications side by side, two-column body, tables spanning
both columns, page N / M header, revision history on a last page) and `paper`
(IEEE-style two columns with a full-width title, authors, abstract and index
terms; Roman-numeral headings with `lang: "en"`, plain numbering and Japanese
labels otherwise). The first
export writes whichever of them is missing into `template_dir`.

- **Existing files are never overwritten.** Edit `<template_dir>/default.typ`
  to restyle every export; delete it to get a fresh copy.
- Select a template with `PipelineConfig::template`: a bare name
  (`Some("report")`) picks a file in `template_dir`; a path
  (`Some("branding/acme.typ")`, absolute or relative to `project_root`) picks
  any `.typ` file below the project root.
- A template defines `conf(title: ..., author: ..., body)`; the generated file
  starts with `#import "<template>": conf` and `#show: conf.with(...)`, then the
  converted body. Cover fields (`subtitle`, `author`, `date`, `doc-id`,
  `version`, `status`, `organization`) and the extended keys (`features`,
  `applications`, `approvers`, `revision-history`, `abstract-text`,
  `index-terms`, `bibliography`, `logo`, `style`) are passed from `CoverMeta`;
  `author` may be a name, a list of names or a list of
  `{name, affiliation, email}`. A `conf` with a `..rest` argument sink receives
  every key. For a customised template without one, fields it does not declare
  are dropped instead of failing the compile, and a `TemplateNoRest` warning
  (`W_DOC_007`) says newer keys are ignored.
- `report.typ` and `spec.typ` import the cover, table of contents, header,
  footer and shared components (`approval-table`, `revision-history-table`,
  `author-block`, `features-list`, `abstract-block`, `index-terms-block`,
  `param-table-style`) from `default.typ`; define a function of the same name
  in them to override one.

## Mermaid diagrams

Fenced `mermaid` code blocks are rendered to SVG when Mermaid CLI (`mmdc`) is installed;
otherwise they stay code blocks and a `MermaidUnavailable` warning is returned.
`mmdc` and a headless Chrome are never bundled; they are found on `PATH`.

## External tools

| Tool                  | Needed for                 | Override variable | Legacy variable      |
|-----------------------|----------------------------|-------------------|----------------------|
| `typst` CLI (>= 0.12) | every export without `bundled-typst` | `M2T_TYPST_BIN`   | `HANDOFF_TYPST_BIN`  |
| `mmdc` (>= 10)        | Mermaid diagrams (optional) | `M2T_MMDC_BIN`    | `HANDOFF_MMDC_BIN`   |
| `chrome-headless-shell` or Chrome | `mmdc` rendering (optional) | `M2T_CHROME_BIN`  | `HANDOFF_CHROME_BIN` |

An override variable wins over the `PATH` search. The `HANDOFF_*` names are the
earlier spelling and are read only when the `M2T_*` variable is unset or empty.
`deps::detect` / `deps::require` expose the same lookup, and a failing
`require` produces an error that names the tool, the required version and how
to install it.

## Feature flags

| Feature         | Default | Effect                                                             |
|-----------------|---------|--------------------------------------------------------------------|
| `bundled-typst` | off     | Compiles the Typst compiler into the binary so PDFs are built in-process; no `typst` CLI is needed. |

Without `bundled-typst` the crate does not compile the Typst dependency tree
(a much faster build) and `Pipeline` runs an external `typst` CLI. With it, the
`bundled` module is available (`compile_pdf`, `font_store`) and
`M2T_TYPST_BIN` is deprecated and ignored (a warning is printed once). Fonts
come from the system, from the directories listed in `TYPST_FONT_PATHS`, and
from the Latin, math and monospace fonts Typst embeds. No CJK font is
embedded: install one (for example Noto Sans CJK JP) for Japanese text, or a
`japanese_font_missing` warning is returned.

```toml
[dependencies]
markdown-to-typst = { version = "0.1", features = ["bundled-typst"] }
```

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.
