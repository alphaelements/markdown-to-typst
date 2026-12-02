//! End-to-end P4 checks: the sample Markdown documents in `samples/` go through
//! the public [`Pipeline`] with each built-in template and a real Typst.
//!
//! The crate itself parses no front matter, so the helpers here do what an
//! application on top of it does: split the YAML block off, deserialize it into
//! [`CoverMeta`], take `template:` from it and hand both to the pipeline.
//! `.aelm` image references are rewritten to the SVG that `aelm render`
//! produced (`samples/circuit.svg`), as an application's `pre_process` hook
//! would.
//!
//! Tests return early when no `typst` executable is found.
//!
//! Golden PDFs (`samples/golden/*-golden.pdf`) are for visual inspection and
//! are never compared pixel by pixel; regenerate them with
//! `cargo test --test e2e_p4 -- --ignored regenerate_golden_pdfs`.

use std::path::{Path, PathBuf};
use std::process::Command;

use markdown_to_typst::convert::split_yaml_frontmatter;
use markdown_to_typst::deps::{self, Tool, ToolStatus};
use markdown_to_typst::pipeline::{ExportOutcome, Pipeline, PipelineConfig};
use markdown_to_typst::template::{AuthorField, BuiltinTemplate, CoverMeta};
use markdown_to_typst::types::PdfWarningCode;

const SAMPLES: [(&str, BuiltinTemplate); 4] = [
    ("report", BuiltinTemplate::Report),
    ("design", BuiltinTemplate::Design),
    ("datasheet", BuiltinTemplate::Datasheet),
    ("paper", BuiltinTemplate::Paper),
];

/// Support files every sample refers to.
const SUPPORT_FILES: [&str; 3] = ["logo.svg", "circuit.svg", "circuit.aelm"];

fn samples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("samples")
}

fn has_samples() -> bool {
    samples_dir().join("report-sample.md").is_file()
}

fn typst() -> Option<PathBuf> {
    match deps::detect(Tool::Typst) {
        ToolStatus::Found { path, .. } if path.as_os_str() != deps::BUNDLED_TYPST_PATH => {
            Some(path)
        }
        _ => None,
    }
}

fn sample_markdown(name: &str) -> String {
    let path = samples_dir().join(format!("{name}-sample.md"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The `template:` key and the cover metadata of a Markdown document.
fn parse_front_matter(markdown: &str) -> Result<(Option<String>, CoverMeta), serde_yaml::Error> {
    let (block, _) = split_yaml_frontmatter(markdown);
    let yaml = block
        .trim_start_matches("---")
        .trim_end()
        .trim_end_matches("---")
        .trim_end_matches("...");
    let meta: CoverMeta = serde_yaml::from_str(yaml)?;
    let value: serde_yaml::Value = serde_yaml::from_str(yaml)?;
    let template = value
        .get("template")
        .and_then(|t| t.as_str())
        .map(str::to_owned);
    Ok((template, meta))
}

/// What an application's `pre_process` hook does for `.aelm` references.
fn aelm_to_svg(markdown: &str) -> String {
    markdown.replace(".aelm)", ".svg)")
}

struct Project {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    templates: PathBuf,
    build: PathBuf,
}

fn project() -> Project {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("project");
    std::fs::create_dir_all(&root).unwrap();
    for file in SUPPORT_FILES {
        let src = samples_dir().join(file);
        if src.is_file() {
            std::fs::copy(&src, root.join(file)).unwrap();
        }
    }
    Project {
        templates: root.join("templates"),
        build: root.join("build"),
        root,
        _tmp: tmp,
    }
}

struct Export {
    outcome: ExportOutcome,
    typ: String,
}

fn export_with(
    p: &Project,
    typst: &Path,
    markdown: &str,
    template: Option<&str>,
    meta: CoverMeta,
) -> anyhow::Result<Export> {
    let mut config = PipelineConfig::new(&p.root, &p.templates, &p.build, &p.build);
    config.template = template;
    config.meta = meta;
    config.pre_process = Some(Box::new(aelm_to_svg));
    let outcome = Pipeline::new(config).export_pdf_with(markdown, "doc", typst, None)?;
    let typ = std::fs::read_to_string(&outcome.typ_path).unwrap();
    Ok(Export { outcome, typ })
}

/// Exports `markdown` the way an application does: template and metadata come
/// from its own front matter.
fn export_markdown(p: &Project, typst: &Path, markdown: &str) -> anyhow::Result<Export> {
    let (template, meta) = parse_front_matter(markdown)?;
    export_with(p, typst, markdown, template.as_deref(), meta)
}

fn assert_is_pdf(path: &Path) {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert!(
        bytes.starts_with(b"%PDF-"),
        "{} is not a PDF",
        path.display()
    );
    assert!(bytes.len() > 2000, "{} is too small", path.display());
}

fn assert_no_image_problems(export: &Export) {
    let image_problems: Vec<_> = export
        .outcome
        .warnings
        .iter()
        .filter(|w| {
            matches!(
                w.code,
                PdfWarningCode::ImageNotFound
                    | PdfWarningCode::ImageUnsupported
                    | PdfWarningCode::ImageOutsideProject
            )
        })
        .collect();
    assert!(image_problems.is_empty(), "{image_problems:?}");
}

/// Text of the document as Typst's HTML export renders it, which (unlike a
/// PDF's compressed glyph streams) can be searched.
fn visible_text(typst: &Path, p: &Project, typ: &Path) -> String {
    let html = p.build.join("doc.html");
    let out = Command::new(typst)
        .args([
            "compile",
            "--features",
            "html",
            "--format",
            "html",
            "--root",
        ])
        .arg(&p.root)
        .arg(typ)
        .arg(&html)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "html export failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    std::fs::read_to_string(&html).unwrap()
}

// -- sample files ------------------------------------------------------------

#[test]
fn the_four_samples_and_their_support_files_exist() {
    if !has_samples() {
        return;
    }
    for (name, _) in SAMPLES {
        assert!(!sample_markdown(name).is_empty(), "{name}");
    }
    for file in SUPPORT_FILES {
        assert!(samples_dir().join(file).is_file(), "{file}");
    }
}

#[test]
fn every_sample_embeds_an_aelm_circuit_and_names_its_template() {
    if !has_samples() {
        return;
    }
    for (name, template) in SAMPLES {
        let markdown = sample_markdown(name);
        assert!(
            markdown.contains("](circuit.aelm)"),
            "{name} has no aelm embed"
        );
        let (declared, _) = parse_front_matter(&markdown).unwrap();
        assert_eq!(declared.as_deref(), Some(template.name()), "{name}");
    }
}

#[test]
fn every_sample_sets_every_extended_front_matter_key() {
    if !has_samples() {
        return;
    }
    for (name, _) in SAMPLES {
        let (_, meta) = parse_front_matter(&sample_markdown(name)).unwrap();
        assert!(meta.features.is_some(), "{name}: features");
        assert!(meta.applications.is_some(), "{name}: applications");
        assert!(meta.approvers.is_some(), "{name}: approvers");
        assert!(meta.revision_history.is_some(), "{name}: revision_history");
        assert!(meta.abstract_text.is_some(), "{name}: abstract");
        assert!(meta.index_terms.is_some(), "{name}: index_terms");
        assert!(meta.style.is_some(), "{name}: style");
        assert_eq!(meta.logo.as_deref(), Some("logo.svg"), "{name}: logo");
    }
}

#[test]
fn every_sample_mixes_japanese_and_english() {
    if !has_samples() {
        return;
    }
    for (name, _) in SAMPLES {
        let markdown = sample_markdown(name);
        let has_japanese = markdown
            .chars()
            .any(|c| ('\u{3040}'..='\u{9fff}').contains(&c));
        let has_english = markdown.contains("the ") || markdown.contains("The ");
        assert!(has_japanese && has_english, "{name}");
    }
}

#[test]
fn the_checked_in_circuit_svg_is_an_svg() {
    if !has_samples() {
        return;
    }
    let svg = std::fs::read_to_string(samples_dir().join("circuit.svg")).unwrap();
    assert!(svg.contains("<svg"));
}

// -- template selection / export ----------------------------------------------

#[test]
fn each_sample_compiles_with_its_named_template() {
    let Some(typst) = typst() else { return };
    if !has_samples() {
        return;
    }
    for (name, template) in SAMPLES {
        let p = project();
        let export = export_markdown(&p, &typst, &sample_markdown(name))
            .unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_is_pdf(&export.outcome.pdf_path);
        assert!(
            export
                .typ
                .contains(&format!("/templates/{}", template.file_name())),
            "{name}: wrong template import\n{}",
            export.typ.lines().take(5).collect::<Vec<_>>().join("\n")
        );
        assert!(
            !export
                .outcome
                .warnings
                .iter()
                .any(|w| w.code == PdfWarningCode::TemplateNoRest),
            "{name}: a built-in template must accept every key"
        );
    }
}

#[test]
fn an_aelm_reference_is_embedded_as_the_rendered_svg() {
    let Some(typst) = typst() else { return };
    if !has_samples() {
        return;
    }
    for (name, _) in SAMPLES {
        let p = project();
        let export = export_markdown(&p, &typst, &sample_markdown(name)).unwrap();
        assert!(
            export.typ.contains("image(\"/circuit.svg\""),
            "{name}: circuit not embedded\n{}",
            export.typ
        );
        assert_no_image_problems(&export);
        assert_is_pdf(&export.outcome.pdf_path);
    }
}

#[test]
fn an_aelm_reference_without_conversion_degrades_with_an_unsupported_warning() {
    let Some(typst) = typst() else { return };
    let p = project();
    let markdown = "# Circuit\n\n![divider](circuit.aelm)\n";
    let mut config = PipelineConfig::new(&p.root, &p.templates, &p.build, &p.build);
    config.meta = CoverMeta {
        title: "Raw".into(),
        ..CoverMeta::default()
    };
    let outcome = Pipeline::new(config)
        .export_pdf_with(markdown, "raw", &typst, None)
        .unwrap();
    assert!(
        outcome
            .warnings
            .iter()
            .any(|w| w.code == PdfWarningCode::ImageUnsupported),
        "{:?}",
        outcome.warnings
    );
    assert_is_pdf(&outcome.pdf_path);
}

#[test]
fn a_circuit_rendered_by_the_aelm_cli_is_embedded_when_aelm_is_installed() {
    let Some(typst) = typst() else { return };
    if !has_samples() {
        return;
    }
    let Ok(rendered) = Command::new("aelm")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
    else {
        return;
    };
    if !rendered {
        return;
    }
    let p = project();
    let svg = p.root.join("circuit.svg");
    std::fs::remove_file(&svg).unwrap();
    let output = Command::new("aelm")
        .arg("render")
        .arg(p.root.join("circuit.aelm"))
        .arg("-o")
        .arg(&svg)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let export = export_markdown(&p, &typst, &sample_markdown("report")).unwrap();
    assert_no_image_problems(&export);
    assert_is_pdf(&export.outcome.pdf_path);
}

#[test]
fn without_a_template_the_crate_default_is_used() {
    let Some(typst) = typst() else { return };
    let p = project();
    let meta = CoverMeta {
        title: "No template".into(),
        ..CoverMeta::default()
    };
    let export = export_with(&p, &typst, "# Body\n\nText.\n", None, meta).unwrap();
    assert!(
        export.typ.contains("/templates/default.typ"),
        "{}",
        export.typ
    );
    assert_is_pdf(&export.outcome.pdf_path);
}

#[test]
fn an_unknown_template_name_fails_naming_the_available_templates() {
    let Some(typst) = typst() else { return };
    let p = project();
    let err = export_with(
        &p,
        &typst,
        "# Body\n",
        Some("nonexistent"),
        CoverMeta::default(),
    )
    .err()
    .expect("an unknown template must fail")
    .to_string();
    assert!(err.contains("nonexistent"), "{err}");
    assert!(err.contains("Available templates"), "{err}");
    for template in BuiltinTemplate::ALL {
        assert!(
            err.contains(template.name()),
            "{} in {err}",
            template.name()
        );
    }
    assert!(!p.build.join("doc.pdf").exists());
}

#[test]
fn the_unknown_template_error_is_reached_through_front_matter_too() {
    let Some(typst) = typst() else { return };
    if !has_samples() {
        return;
    }
    let p = project();
    let markdown = sample_markdown("report").replace("template: report", "template: nonexistent");
    let err = export_markdown(&p, &typst, &markdown).err().unwrap();
    assert!(err.to_string().contains("nonexistent"), "{err:#}");
}

// -- front matter keys ---------------------------------------------------------

#[test]
fn the_extended_front_matter_keys_parse_into_cover_meta() {
    if !has_samples() {
        return;
    }
    let (template, meta) = parse_front_matter(&sample_markdown("design")).unwrap();
    assert_eq!(template.as_deref(), Some("design"));
    assert_eq!(meta.doc_id.as_deref(), Some("BA13918-PWR-ARCH-001"));
    let approvers = meta.approvers.unwrap();
    assert_eq!(approvers.len(), 3);
    assert_eq!(approvers[0].name.as_deref(), Some("設計太郎"));
    assert_eq!(approvers[1].name, None, "an omitted name is an empty cell");
    assert_eq!(meta.revision_history.unwrap().len(), 3);
    assert_eq!(meta.features.unwrap().len(), 2);
    assert_eq!(meta.applications.unwrap().len(), 2);
    assert!(meta.abstract_text.unwrap().contains("アーキテクチャ"));
    assert_eq!(meta.index_terms.unwrap().len(), 2);
    let style = meta.style.unwrap();
    assert_eq!(style.accent_color.as_deref(), Some("#26a269"));
    assert_eq!(style.table_header_fill.as_deref(), Some("#e5f4ec"));
    assert_eq!(style.table_stripe_fill.as_deref(), Some("#f4faf7"));
    assert_eq!(meta.logo.as_deref(), Some("logo.svg"));
}

#[test]
fn a_detailed_author_list_parses_from_yaml() {
    if !has_samples() {
        return;
    }
    let (_, meta) = parse_front_matter(&sample_markdown("paper")).unwrap();
    let Some(AuthorField::Detailed(authors)) = meta.author else {
        panic!("expected detailed authors, got {:?}", meta.author);
    };
    assert_eq!(authors.len(), 2);
    assert_eq!(
        authors[1].affiliation.as_deref(),
        Some("University of Tokyo")
    );
}

#[test]
fn every_author_shape_parses_from_yaml() {
    let single = parse_front_matter("---\ntitle: T\nauthor: \"太郎\"\n---\n")
        .unwrap()
        .1;
    assert_eq!(single.author, Some(AuthorField::Single("太郎".into())));
    let list = parse_front_matter("---\ntitle: T\nauthor: [A, B]\n---\n")
        .unwrap()
        .1;
    assert_eq!(
        list.author,
        Some(AuthorField::SimpleList(vec!["A".into(), "B".into()]))
    );
}

#[test]
fn a_front_matter_without_extended_keys_still_parses() {
    let (template, meta) = parse_front_matter("---\ntitle: Old\nauthor: A\n---\nbody\n").unwrap();
    assert_eq!(template, None);
    assert_eq!(meta.title, "Old");
    assert!(meta.approvers.is_none() && meta.features.is_none() && meta.style.is_none());
}

// -- cross-template / type mismatch ---------------------------------------------

#[test]
fn report_with_approvers_compiles_and_shows_them() {
    let Some(typst) = typst() else { return };
    let p = project();
    let markdown = "---\ntitle: Cross\ntemplate: report\napprovers:\n  - role: Lead\n    name: Approver Zed\n  - role: QA\n---\n# Body\n\nText.\n";
    let export = export_markdown(&p, &typst, markdown).unwrap();
    assert_is_pdf(&export.outcome.pdf_path);
    assert!(
        export.typ.contains("Approver Zed") && export.typ.contains("Lead"),
        "approvers must reach the template call\n{}",
        export.typ
    );
    let text = visible_text(&typst, &p, &export.outcome.typ_path);
    assert!(text.contains("Approver Zed"), "{text}");
    assert!(text.contains("Lead") && text.contains("QA"), "{text}");
}

#[test]
fn every_template_accepts_every_extended_key_from_every_sample() {
    let Some(typst) = typst() else { return };
    if !has_samples() {
        return;
    }
    for (name, _) in SAMPLES {
        let (_, meta) = parse_front_matter(&sample_markdown(name)).unwrap();
        for (target, template) in SAMPLES {
            let p = project();
            let export = export_with(
                &p,
                &typst,
                &sample_markdown(name),
                Some(template.name()),
                meta.clone(),
            )
            .unwrap_or_else(|e| panic!("{name} metadata in {target}: {e:#}"));
            assert_is_pdf(&export.outcome.pdf_path);
        }
    }
}

#[test]
fn approvers_given_as_a_string_is_a_clear_front_matter_error() {
    let markdown = "---\ntitle: T\napprovers: \"太郎\"\n---\nbody\n";
    let err = parse_front_matter(markdown).unwrap_err().to_string();
    assert!(err.contains("approvers"), "{err}");
    assert!(err.contains("string") || err.contains("sequence"), "{err}");
}

#[test]
fn other_type_mismatches_name_their_key() {
    for (yaml, key) in [
        ("features: \"fast\"", "features"),
        ("revision_history: [\"a\"]", "revision_history"),
        ("style: \"red\"", "style"),
        ("index_terms: 3", "index_terms"),
    ] {
        let err = parse_front_matter(&format!("---\ntitle: T\n{yaml}\n---\n"))
            .unwrap_err()
            .to_string();
        assert!(err.contains(key), "{key}: {err}");
    }
}

#[test]
fn a_type_mismatch_stops_the_export_before_any_file_is_written() {
    let Some(typst) = typst() else { return };
    let p = project();
    let markdown = "---\ntitle: T\ntemplate: report\napprovers: \"太郎\"\n---\n# Body\n";
    let err = export_markdown(&p, &typst, markdown).err().unwrap();
    assert!(format!("{err:#}").contains("approvers"), "{err:#}");
    assert!(!p.build.exists());
}

// -- templates without a ..rest sink --------------------------------------------

/// A template customised before the extended keys existed: the font and cover
/// parameters of the first template contract, and no `..rest` sink.
const LEGACY_TEMPLATE: &str = "#let conf(title: none, subtitle: none, author: none, date: none, font-sans: none, font-serif: none, doc) = {\n  set document(title: title)\n  doc\n}\n";

#[test]
fn a_customised_template_without_rest_warns_and_still_compiles() {
    let Some(typst) = typst() else { return };
    if !has_samples() {
        return;
    }
    let p = project();
    std::fs::create_dir_all(&p.templates).unwrap();
    std::fs::write(p.templates.join("legacy.typ"), LEGACY_TEMPLATE).unwrap();
    let (_, meta) = parse_front_matter(&sample_markdown("design")).unwrap();
    let export = export_with(&p, &typst, "# Body\n\nText.\n", Some("legacy"), meta).unwrap();
    assert_is_pdf(&export.outcome.pdf_path);
    let warning = export
        .outcome
        .warnings
        .iter()
        .find(|w| w.code == PdfWarningCode::TemplateNoRest)
        .unwrap_or_else(|| panic!("{:?}", export.outcome.warnings));
    assert!(warning.message.contains("..rest"), "{}", warning.message);
    assert!(
        !export.typ.contains("approvers:") && !export.typ.contains("revision-history:"),
        "keys the template cannot take must not reach it\n{}",
        export.typ
    );
}

#[test]
fn a_template_with_a_rest_sink_gets_every_key_and_no_warning() {
    let Some(typst) = typst() else { return };
    if !has_samples() {
        return;
    }
    let p = project();
    std::fs::create_dir_all(&p.templates).unwrap();
    let modern =
        "#let conf(title: none, ..rest, doc) = {\n  set document(title: title)\n  doc\n}\n";
    std::fs::write(p.templates.join("modern.typ"), modern).unwrap();
    let (_, meta) = parse_front_matter(&sample_markdown("design")).unwrap();
    let export = export_with(&p, &typst, "# Body\n", Some("modern"), meta).unwrap();
    assert_is_pdf(&export.outcome.pdf_path);
    assert!(export.typ.contains("approvers:"), "{}", export.typ);
    assert!(!export
        .outcome
        .warnings
        .iter()
        .any(|w| w.code == PdfWarningCode::TemplateNoRest));
}

// -- golden PDFs -----------------------------------------------------------------

fn golden_path(name: &str) -> PathBuf {
    samples_dir()
        .join("golden")
        .join(format!("{name}-golden.pdf"))
}

#[test]
fn a_golden_pdf_exists_for_each_template() {
    if !has_samples() {
        return;
    }
    for (name, _) in SAMPLES {
        assert_is_pdf(&golden_path(name));
    }
}

#[test]
#[ignore = "rewrites samples/golden; run on purpose after a template change"]
fn regenerate_golden_pdfs() {
    let typst = typst().expect("typst is required to regenerate the golden PDFs");
    std::fs::create_dir_all(samples_dir().join("golden")).unwrap();
    for (name, _) in SAMPLES {
        let p = project();
        let export = export_markdown(&p, &typst, &sample_markdown(name))
            .unwrap_or_else(|e| panic!("{name}: {e:#}"));
        std::fs::copy(&export.outcome.pdf_path, golden_path(name)).unwrap();
    }
}
