//! The `datasheet` and `paper` built-in templates, compiled by a real Typst.
//! Tests skip (return early) when no `typst` executable is found.

use std::path::{Path, PathBuf};
use std::process::Command;

use markdown_to_typst::deps::{self, Tool, ToolStatus};
use markdown_to_typst::pipeline::{Pipeline, PipelineConfig};
use markdown_to_typst::template::{
    ensure_templates, render_preamble, typst_import_path, Approver, AuthorField, AuthorInfo,
    BuiltinTemplate, CoverMeta, FontSelection, RevisionEntry, StyleOverrides,
};

const SAMPLE_MARKDOWN: &str = "\
# Introduction

The converter handles *emphasis*, `code` and a table.

## Electrical characteristics

| Parameter | Min | Typ | Max | Unit |
|-----------|-----|-----|-----|------|
| Input voltage | 4.5 | 12 | 56 | V |
| Output current | 0 | 5 | 10 | A |
| Switching frequency | 100 | 300 | 600 | kHz |

![A figure](/figure.svg)

### Details

Body text with a cite and more words so that the columns fill up.
";

fn typst() -> Option<PathBuf> {
    match deps::detect(Tool::Typst) {
        ToolStatus::Found { path, .. } if path.as_os_str() != deps::BUNDLED_TYPST_PATH => {
            Some(path)
        }
        _ => None,
    }
}

struct Project {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    templates: PathBuf,
}

fn project() -> Project {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("project");
    let templates = root.join("templates");
    std::fs::create_dir_all(&templates).unwrap();
    ensure_templates(&templates).unwrap();
    std::fs::write(
        root.join("logo.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#1a5fb4"/></svg>"##,
    )
    .unwrap();
    std::fs::write(
        root.join("figure.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 400"><rect width="800" height="400" fill="#dde6f3"/><circle cx="400" cy="200" r="120" fill="#1a5fb4"/></svg>"##,
    )
    .unwrap();
    std::fs::write(
        root.join("refs.bib"),
        "@book{knuth, author={Donald Knuth}, title={The Art of Computer Programming}, year={1968}, publisher={Addison-Wesley}}\n",
    )
    .unwrap();
    Project {
        _tmp: tmp,
        root,
        templates,
    }
}

fn compile(typst: &Path, root: &Path, source: &str) -> Result<(), String> {
    let typ = root.join("doc.typ");
    std::fs::write(&typ, source).unwrap();
    let out = Command::new(typst)
        .arg("compile")
        .arg("--root")
        .arg(root)
        .arg(&typ)
        .arg(root.join("doc.pdf"))
        .output()
        .unwrap();
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

fn full_meta() -> CoverMeta {
    CoverMeta {
        title: "LM5176 \"Buck-Boost\"".into(),
        subtitle: Some("Wide VIN Range Synchronous Controller".into()),
        author: Some(AuthorField::Detailed(vec![
            AuthorInfo {
                name: "Taro".into(),
                affiliation: Some("Acme".into()),
                email: Some("t@example.com".into()),
            },
            AuthorInfo {
                name: "Hanako".into(),
                affiliation: Some("Beta".into()),
                email: None,
            },
            AuthorInfo {
                name: "Jiro".into(),
                affiliation: None,
                email: None,
            },
            AuthorInfo {
                name: "Saburo".into(),
                affiliation: Some("Gamma".into()),
                email: Some("s@example.com".into()),
            },
        ])),
        date: Some("2026-12".into()),
        doc_id: Some("SNVSAI1D".into()),
        version: Some("Rev. D".into()),
        status: Some("Draft".into()),
        organization: Some("Acme Corp".into()),
        documents: vec!["One".into(), "Two".into()],
        features: Some(vec![
            "4.5-V to 56-V input".into(),
            "Up to 10-A output".into(),
        ]),
        applications: Some(vec!["Automotive".into(), "Telecom".into()]),
        approvers: Some(vec![
            Approver {
                role: "Lead".into(),
                name: Some("Taro".into()),
            },
            Approver {
                role: "QA".into(),
                name: None,
            },
        ]),
        revision_history: Some(vec![RevisionEntry {
            version: "1.0".into(),
            date: "2026-01-01".into(),
            author: "Taro".into(),
            description: "First".into(),
        }]),
        abstract_text: Some("This is the \"description\" of the part \\ with a break.".into()),
        index_terms: Some(vec!["buck-boost".into(), "controller".into()]),
        bibliography: Some("refs.bib".into()),
        logo: Some("logo.svg".into()),
        style: Some(StyleOverrides {
            accent_color: Some("#ff0000".into()),
            table_header_fill: Some("#eeeeee".into()),
            table_stripe_fill: Some("#f8f8f8".into()),
        }),
        ..CoverMeta::default()
    }
}

fn typst_body_from_markdown(p: &Project) -> String {
    let mut options = markdown_to_typst::convert::ConvertOptions::new(&p.root);
    markdown_to_typst::convert::markdown_to_typst(SAMPLE_MARKDOWN, &mut options).typst
}

fn document(
    p: &Project,
    template: BuiltinTemplate,
    meta: &CoverMeta,
    conf_args: &str,
    body: &str,
) -> String {
    let import = typst_import_path(&p.root, &p.templates.join(template.file_name())).unwrap();
    let preamble = render_preamble(&import, meta, &FontSelection::default());
    let preamble = preamble.replacen("conf.with(\n", &format!("conf.with(\n  {conf_args}\n"), 1);
    format!("{preamble}{body}\n")
}

const NEW_TEMPLATES: [BuiltinTemplate; 2] = [BuiltinTemplate::Datasheet, BuiltinTemplate::Paper];

#[test]
fn sample_markdown_compiles_for_each_template_in_both_languages() {
    let Some(typst) = typst() else { return };
    let p = project();
    let body = typst_body_from_markdown(&p);
    for t in NEW_TEMPLATES {
        for lang in ["lang: \"ja\",", "lang: \"en\","] {
            for meta in [&full_meta(), &CoverMeta::default()] {
                let src = document(&p, t, meta, lang, &body);
                compile(&typst, &p.root, &src)
                    .unwrap_or_else(|e| panic!("{} / {lang}: {e}\n{src}", t.file_name()));
            }
        }
    }
}

#[test]
fn the_pipeline_exports_a_pdf_with_each_template() {
    if typst().is_none() {
        return;
    }
    for t in NEW_TEMPLATES {
        let p = project();
        let build = p.root.join("build");
        let mut config = PipelineConfig::new(&p.root, &p.templates, &build, &build);
        config.template = Some(t.name());
        config.meta = full_meta();
        let outcome = Pipeline::new(config)
            .export_pdf(SAMPLE_MARKDOWN, "sample")
            .unwrap_or_else(|e| panic!("{}: {e:#}", t.name()));
        let bytes = std::fs::read(&outcome.pdf_path).unwrap();
        assert!(bytes.starts_with(b"%PDF-"), "{}", t.name());
        assert!(
            outcome
                .warnings
                .iter()
                .all(|w| !format!("{:?}", w.code).contains("Template")),
            "{}: {:?}",
            t.name(),
            outcome.warnings
        );
    }
}

#[test]
fn every_author_shape_compiles_in_both_templates() {
    let Some(typst) = typst() else { return };
    let p = project();
    for t in NEW_TEMPLATES {
        for author in [
            AuthorField::Single("Taro".into()),
            AuthorField::SimpleList(vec!["Taro".into(), "Hanako".into()]),
        ] {
            let meta = CoverMeta {
                title: "T".into(),
                author: Some(author.clone()),
                ..CoverMeta::default()
            };
            let src = document(&p, t, &meta, "", "Body.");
            compile(&typst, &p.root, &src)
                .unwrap_or_else(|e| panic!("{} / {author:?}: {e}", t.file_name()));
        }
    }
}

#[test]
fn an_unknown_key_is_absorbed_by_each_template() {
    let Some(typst) = typst() else { return };
    let p = project();
    for t in NEW_TEMPLATES {
        let src = document(&p, t, &CoverMeta::default(), "future-key: \"x\",", "Body.");
        compile(&typst, &p.root, &src).unwrap_or_else(|e| panic!("{}: {e}", t.file_name()));
    }
}

#[test]
fn show_cover_false_and_show_toc_true_compile() {
    let Some(typst) = typst() else { return };
    let p = project();
    for t in NEW_TEMPLATES {
        let src = document(
            &p,
            t,
            &full_meta(),
            "show-cover: false, show-toc: true, toc-depth: 2,",
            "= One\n\n== Two\n\nBody.",
        );
        compile(&typst, &p.root, &src).unwrap_or_else(|e| panic!("{}: {e}", t.file_name()));
    }
}

#[test]
fn datasheet_body_is_two_columns_and_the_paper_has_a_twelve_point_gutter() {
    let Some(typst) = typst() else { return };
    let p = project();
    let probe = "= Probe\n\n#context assert.eq(page.columns, 2)\n#context assert.eq(columns.gutter, 12pt)\n";
    let src = document(
        &p,
        BuiltinTemplate::Paper,
        &full_meta(),
        "lang: \"en\",",
        probe,
    );
    compile(&typst, &p.root, &src).unwrap_or_else(|e| panic!("paper: {e}"));

    let probe = "= Probe\n\n#context assert.eq(page.columns, 2)\n";
    let src = document(&p, BuiltinTemplate::Datasheet, &full_meta(), "", probe);
    compile(&typst, &p.root, &src).unwrap_or_else(|e| panic!("datasheet: {e}"));
}

#[test]
fn paper_headings_are_roman_in_english_and_plain_in_japanese() {
    let Some(typst) = typst() else { return };
    let p = project();
    let body = "= Intro\n\n== Sub\n\n=== Deep\n\nBody.\n#context {\n  let hs = query(heading)\n  let n(h, ..c) = numbering(h.numbering, ..c)\n  ROMAN_CHECKS\n}\n";
    let en = body.replace(
        "ROMAN_CHECKS",
        "assert.eq(n(hs.at(0), 2), \"II.\")\n  assert.eq(n(hs.at(1), 1, 2), \"B.\")\n  assert.eq(n(hs.at(2), 1, 1, 3), \"3)\")",
    );
    let src = document(
        &p,
        BuiltinTemplate::Paper,
        &full_meta(),
        "lang: \"en\",",
        &en,
    );
    compile(&typst, &p.root, &src).unwrap_or_else(|e| panic!("en: {e}"));

    let ja = body.replace(
        "ROMAN_CHECKS",
        "assert.eq(n(hs.at(0), 2), \"2\")\n  assert.eq(n(hs.at(1), 1, 2), \"1.2\")",
    );
    let src = document(
        &p,
        BuiltinTemplate::Paper,
        &full_meta(),
        "lang: \"ja\",",
        &ja,
    );
    compile(&typst, &p.root, &src).unwrap_or_else(|e| panic!("ja: {e}"));
}

#[test]
fn paper_figure_and_table_captions_follow_the_language() {
    let Some(typst) = typst() else { return };
    let p = project();
    let body = "#figure(image(\"/figure.svg\"), caption: [Fig])\n#figure(table(columns: 2, [a], [b]), caption: [Tab])\n#context {\n  let fs = query(figure)\n  SUPPLEMENTS\n}\n";
    let en = body.replace(
        "SUPPLEMENTS",
        "assert.eq(fs.at(0).supplement, [Fig.])\n  assert.eq(fs.at(1).supplement, [TABLE])",
    );
    let src = document(
        &p,
        BuiltinTemplate::Paper,
        &CoverMeta::default(),
        "lang: \"en\",",
        &en,
    );
    compile(&typst, &p.root, &src).unwrap_or_else(|e| panic!("en: {e}"));
    let ja = body.replace(
        "SUPPLEMENTS",
        "assert.eq(fs.at(0).supplement, [図])\n  assert.eq(fs.at(1).supplement, [表])",
    );
    let src = document(
        &p,
        BuiltinTemplate::Paper,
        &CoverMeta::default(),
        "lang: \"ja\",",
        &ja,
    );
    compile(&typst, &p.root, &src).unwrap_or_else(|e| panic!("ja: {e}"));
}

#[test]
fn a_user_bibliography_passthrough_works_with_the_paper_template() {
    let Some(typst) = typst() else { return };
    let p = project();
    let body = "Cites @knuth.\n\n#bibliography(\"/refs.bib\")\n";
    let src = document(&p, BuiltinTemplate::Paper, &CoverMeta::default(), "", body);
    compile(&typst, &p.root, &src).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn the_front_matter_bibliography_key_is_listed_by_each_template() {
    let Some(typst) = typst() else { return };
    let p = project();
    for t in NEW_TEMPLATES {
        let body = "Cites @knuth.\n#context assert(query(bibliography).len() == 1)\n";
        let src = document(&p, t, &full_meta(), "", body);
        compile(&typst, &p.root, &src).unwrap_or_else(|e| panic!("{}: {e}", t.file_name()));
    }
}

#[test]
fn a_long_table_does_not_break_the_datasheet() {
    let Some(typst) = typst() else { return };
    let p = project();
    let mut body = String::from("= Long\n\n#table(columns: 3,\n  table.header([A], [B], [C]),\n");
    for i in 0..150 {
        body.push_str(&format!("  [r{i}], [x], [y],\n"));
    }
    body.push_str(")\n");
    let src = document(
        &p,
        BuiltinTemplate::Datasheet,
        &CoverMeta::default(),
        "",
        &body,
    );
    compile(&typst, &p.root, &src).unwrap_or_else(|e| panic!("{e}"));
}
