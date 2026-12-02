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
use markdown_to_typst::template::{CoverMeta, FontOverride};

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
fn a_font_override_reaches_the_generated_preamble() {
    if !typst_available() {
        eprintln!("skipped: no Typst available");
        return;
    }
    let p = project();
    let templates = p.root.join("templates");
    let build = p.root.join("build");
    let mut config = PipelineConfig::new(&p.root, &templates, &build, &build);
    config.font_override = FontOverride {
        sans: Some("Override Sans".into()),
        serif: Some("Override Serif".into()),
    };

    let outcome = Pipeline::new(config)
        .export_pdf("# Fonts\n\nBody.\n", "override")
        .expect("export");

    let typ = std::fs::read_to_string(&outcome.typ_path).unwrap();
    assert!(typ.contains("font-sans: (\"Override Sans\", ),"), "{typ}");
    assert!(typ.contains("font-serif: (\"Override Serif\", ),"), "{typ}");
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

#[cfg(feature = "bundled-typst")]
mod extra_fonts {
    use super::*;
    use markdown_to_typst::bundled::font_store;
    use markdown_to_typst::types::FontData;

    /// A copy of an embedded font whose family names are all `Q`s, so only a
    /// compile that received this font can use the returned family. The name
    /// table stores names as UTF-16BE (the PostScript name, which the PDF
    /// embeds, as ASCII), so both spellings are patched in place at equal
    /// length.
    fn renamed_font() -> (FontData, String) {
        let font = &font_store().fonts()[0];
        let family = font.info().family.clone();
        assert!(family.is_ascii(), "the first embedded font is {family}");
        let renamed: String = family
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { 'Q' } else { c })
            .collect();
        let mut bytes = font.data().to_vec();
        let utf16 = |s: &str| {
            s.encode_utf16()
                .flat_map(u16::to_be_bytes)
                .collect::<Vec<u8>>()
        };
        let patched = replace_all(&mut bytes, &utf16(&family), &utf16(&renamed));
        assert!(patched > 0, "no UTF-16 family name found in {family}");
        let (stem, renamed_stem) = (family.replace(' ', ""), renamed.replace(' ', ""));
        replace_all(&mut bytes, stem.as_bytes(), renamed_stem.as_bytes());
        replace_all(&mut bytes, &utf16(&stem), &utf16(&renamed_stem));
        (FontData::new("renamed.otf", bytes), renamed)
    }

    fn replace_all(bytes: &mut [u8], from: &[u8], to: &[u8]) -> usize {
        assert_eq!(from.len(), to.len());
        let mut count = 0;
        let mut at = 0;
        while let Some(found) = bytes[at..].windows(from.len()).position(|w| w == from) {
            let start = at + found;
            bytes[start..start + from.len()].copy_from_slice(to);
            at = start + from.len();
            count += 1;
        }
        count
    }

    fn pdf_embeds_a_renamed_font(pdf: &[u8]) -> bool {
        let needle = b"QQQQQQ";
        pdf.windows(needle.len()).any(|w| w == needle)
    }

    /// Exports a document that sets `family` as its text font.
    fn export(family: &str, extra_fonts: Vec<FontData>) -> Vec<u8> {
        let p = project();
        let templates = p.root.join("templates");
        let build = p.root.join("build");
        let mut config = PipelineConfig::new(&p.root, &templates, &build, &build);
        config.meta.title = "Fonts".into();
        config.extra_fonts = extra_fonts;
        let markdown = format!("```typst\n#set text(font: \"{family}\")\n```\n\nBody text.\n");
        let outcome = Pipeline::new(config)
            .export_pdf(&markdown, "fonts")
            .expect("export");
        std::fs::read(&outcome.pdf_path).unwrap()
    }

    #[test]
    fn a_font_in_the_config_is_the_one_the_compiler_embeds() {
        let (font, family) = renamed_font();

        let pdf = export(&family, vec![font]);

        assert!(pdf.starts_with(b"%PDF-"));
        assert!(
            pdf_embeds_a_renamed_font(&pdf),
            "the PDF does not embed the supplied font"
        );
    }

    #[test]
    fn without_the_font_in_the_config_the_family_falls_back() {
        let (_, family) = renamed_font();

        let pdf = export(&family, Vec::new());

        assert!(pdf.starts_with(b"%PDF-"));
        assert!(
            !pdf_embeds_a_renamed_font(&pdf),
            "the renamed family exists without being supplied"
        );
    }

    #[test]
    fn an_extra_font_that_is_not_a_font_fails_the_export_by_name() {
        let p = project();
        let templates = p.root.join("templates");
        let build = p.root.join("build");
        let mut config = PipelineConfig::new(&p.root, &templates, &build, &build);
        config.extra_fonts = vec![FontData::new("broken.otf", b"junk".to_vec())];

        let err = Pipeline::new(config)
            .export_pdf("# Fonts\n", "fonts")
            .unwrap_err()
            .to_string();

        assert!(err.contains("broken.otf"), "{err}");
        assert!(!build.join("fonts.pdf").exists());
    }
}
