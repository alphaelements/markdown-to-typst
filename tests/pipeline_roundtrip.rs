//! Markdown -> PDF round trip through the public [`Pipeline`] API, with no
//! application on top: the crate on its own turns Markdown into a PDF file.
//!
//! The compile needs Typst: the compiler built into a `bundled-typst` build, or
//! a `typst` CLI on `PATH` otherwise. Without either the tests have nothing to
//! run and return early (the unit tests in `src/pipeline.rs` cover the
//! orchestration against a stand-in executable).

use std::path::Path;

use markdown_to_typst::bundle_layout::{HeaderOptions, PageBreakStyle};
use markdown_to_typst::deps::{self, Tool, ToolStatus};
use markdown_to_typst::pipeline::{BundleEntry, Pipeline, PipelineConfig};
use markdown_to_typst::template::CoverMeta;

fn typst_available() -> bool {
    matches!(deps::detect(Tool::Typst), ToolStatus::Found { .. })
}

fn assert_is_pdf(path: &Path) {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert!(
        bytes.starts_with(b"%PDF-"),
        "{} is not a PDF",
        path.display()
    );
    assert!(
        bytes.len() > 500,
        "{} is suspiciously small",
        path.display()
    );
}

struct Project {
    _tmp: tempfile::TempDir,
    root: std::path::PathBuf,
}

fn project() -> Project {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("project");
    std::fs::create_dir_all(&root).unwrap();
    Project { _tmp: tmp, root }
}

#[test]
fn a_markdown_document_becomes_a_pdf() {
    if !typst_available() {
        eprintln!("skipped: no Typst available");
        return;
    }
    let p = project();
    let templates = p.root.join("templates");
    let build = p.root.join("build");
    let mut config = PipelineConfig::new(&p.root, &templates, &build, &build);
    config.meta = CoverMeta {
        title: "Round trip".into(),
        ..CoverMeta::default()
    };

    let outcome = Pipeline::new(config)
        .export_pdf(
            "# Round trip\n\nSome *emphasis*, `code` and a table:\n\n| a | b |\n|---|---|\n| 1 | 2 |\n",
            "round-trip",
        )
        .expect("export");

    assert_eq!(outcome.pdf_path, build.join("round-trip.pdf"));
    assert_eq!(outcome.typ_path, build.join("round-trip.typ"));
    assert_is_pdf(&outcome.pdf_path);
    assert!(templates.join("default.typ").is_file());
    assert!(
        outcome.typst_version.is_some(),
        "the Typst version is reported"
    );
    let typ = std::fs::read_to_string(&outcome.typ_path).unwrap();
    assert!(typ.contains("= Round trip"), "{typ}");
}

#[test]
fn the_pre_process_hook_is_applied_before_conversion() {
    if !typst_available() {
        eprintln!("skipped: no Typst available");
        return;
    }
    let p = project();
    let templates = p.root.join("templates");
    let build = p.root.join("build");
    let mut config = PipelineConfig::new(&p.root, &templates, &build, &build);
    config.meta.title = "Hook".into();
    config.pre_process = Some(Box::new(|md| md.replace("INTERNAL ", "")));

    let outcome = Pipeline::new(config)
        .export_pdf("INTERNAL visible text\n", "hook")
        .expect("export");

    assert_is_pdf(&outcome.pdf_path);
    let typ = std::fs::read_to_string(&outcome.typ_path).unwrap();
    assert!(
        typ.contains("visible text") && !typ.contains("INTERNAL"),
        "{typ}"
    );
}

#[test]
fn several_documents_become_one_bundle_pdf() {
    if !typst_available() {
        eprintln!("skipped: no Typst available");
        return;
    }
    let p = project();
    let templates = p.root.join("templates");
    let build = p.root.join("build");
    let mut config = PipelineConfig::new(&p.root, &templates, &build, &build);
    config.meta.title = "Pack".into();
    let entries = [
        BundleEntry {
            title: "Alpha",
            level: 1,
            markdown: "# Alpha\n\nfirst\n",
        },
        BundleEntry {
            title: "Beta",
            level: 1,
            markdown: "# Beta\n\nsecond\n",
        },
    ];

    let outcome = Pipeline::new(config)
        .export_bundle(
            &entries,
            "pack",
            PageBreakStyle::Break,
            Some(HeaderOptions::default()),
        )
        .expect("bundle");

    assert_is_pdf(&outcome.pdf_path);
    let typ = std::fs::read_to_string(&outcome.typ_path).unwrap();
    assert!(typ.contains("documents: (\"Alpha\", \"Beta\", )"), "{typ}");
}

#[test]
fn an_invalid_slug_is_rejected_without_writing_anything() {
    if !typst_available() {
        eprintln!("skipped: no Typst available");
        return;
    }
    let p = project();
    let templates = p.root.join("templates");
    let build = p.root.join("build");
    let config = PipelineConfig::new(&p.root, &templates, &build, &build);
    let err = Pipeline::new(config)
        .export_pdf("x\n", "../escape")
        .unwrap_err();
    assert!(err.to_string().contains("Invalid document slug"), "{err}");
    assert!(!build.exists());
}
