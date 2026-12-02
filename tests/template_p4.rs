//! The built-in templates against the extended front matter keys, compiled by
//! a real Typst. Skipped (returns early) when no `typst` executable is found.

use std::path::{Path, PathBuf};
use std::process::Command;

use markdown_to_typst::deps::{self, Tool, ToolStatus};
use markdown_to_typst::template::{
    ensure_templates, render_preamble, typst_import_path, Approver, AuthorField, AuthorInfo,
    BuiltinTemplate, CoverMeta, FontSelection, RevisionEntry, StyleOverrides,
};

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
        title: "Full \"doc\"".into(),
        subtitle: Some("Sub".into()),
        author: Some(AuthorField::Detailed(vec![
            AuthorInfo {
                name: "Taro".into(),
                affiliation: Some("Acme".into()),
                email: Some("t@example.com".into()),
            },
            AuthorInfo {
                name: "Hanako".into(),
                affiliation: None,
                email: None,
            },
        ])),
        doc_id: Some("D-1".into()),
        version: Some("1.0".into()),
        status: Some("Draft".into()),
        organization: Some("Acme".into()),
        features: Some(vec!["Fast".into(), "Small".into()]),
        applications: Some(vec!["Robots".into()]),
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
        abstract_text: Some("say \"hi\" \\ there".into()),
        index_terms: Some(vec!["a".into(), "b".into()]),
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

fn document(p: &Project, template: BuiltinTemplate, meta: &CoverMeta, extra_arg: &str) -> String {
    let import = typst_import_path(&p.root, &p.templates.join(template.file_name())).unwrap();
    let preamble = render_preamble(&import, meta, &FontSelection::default());
    let preamble = preamble.replacen("conf.with(\n", &format!("conf.with(\n  {extra_arg}\n"), 1);
    format!(
        "{preamble}= Heading\n\nBody with a cite @knuth.\n\n#table(columns: 2, [a], [b], [c], [d], [e], [f])\n"
    )
}

#[test]
fn every_builtin_compiles_with_every_extended_key_unset() {
    let Some(typst) = typst() else { return };
    let p = project();
    for t in BuiltinTemplate::ALL {
        let src = document(&p, t, &CoverMeta::default(), "");
        let src = src.replace("Body with a cite @knuth.", "Body.");
        compile(&typst, &p.root, &src).unwrap_or_else(|e| panic!("{}: {e}", t.file_name()));
    }
}

#[test]
fn every_builtin_compiles_with_every_extended_key_set() {
    let Some(typst) = typst() else { return };
    let p = project();
    for t in BuiltinTemplate::ALL {
        for lang in ["lang: \"ja\",", "lang: \"en\","] {
            let src = document(&p, t, &full_meta(), lang);
            compile(&typst, &p.root, &src)
                .unwrap_or_else(|e| panic!("{} / {lang}: {e}\n{src}", t.file_name()));
        }
    }
}

#[test]
fn every_builtin_compiles_with_each_author_shape() {
    let Some(typst) = typst() else { return };
    let p = project();
    for t in BuiltinTemplate::ALL {
        for author in [
            AuthorField::Single("Taro".into()),
            AuthorField::SimpleList(vec!["Taro".into(), "Hanako".into()]),
            AuthorField::Detailed(vec![AuthorInfo {
                name: "Taro".into(),
                affiliation: None,
                email: None,
            }]),
        ] {
            let meta = CoverMeta {
                title: "T".into(),
                author: Some(author.clone()),
                ..CoverMeta::default()
            };
            let src = document(&p, t, &meta, "").replace("Body with a cite @knuth.", "Body.");
            compile(&typst, &p.root, &src)
                .unwrap_or_else(|e| panic!("{} / {author:?}: {e}", t.file_name()));
        }
    }
}

#[test]
fn every_builtin_absorbs_an_unknown_key_in_its_rest_sink() {
    let Some(typst) = typst() else { return };
    let p = project();
    for t in BuiltinTemplate::ALL {
        let src = document(&p, t, &CoverMeta::default(), "future-key: \"x\",")
            .replace("Body with a cite @knuth.", "Body.");
        compile(&typst, &p.root, &src).unwrap_or_else(|e| panic!("{}: {e}", t.file_name()));
    }
}

#[test]
fn a_template_without_a_rest_sink_still_compiles_via_restriction() {
    let Some(typst) = typst() else { return };
    let p = project();
    let legacy = "#let conf(title: none, subtitle: none, author: none, date: none, doc) = { set document(title: title); doc }\n";
    std::fs::write(p.templates.join("legacy.typ"), legacy).unwrap();
    let meta = full_meta().restrict_to_template(legacy);
    let preamble = markdown_to_typst::template::render_preamble_for_template(
        "/templates/legacy.typ",
        &meta,
        &FontSelection::default(),
        legacy,
    );
    compile(&typst, &p.root, &format!("{preamble}body\n")).unwrap();
}

fn components_document(body: &str) -> String {
    format!("#import \"/templates/default.typ\": *\n{body}\n")
}

#[test]
fn shared_components_are_importable_and_render_nothing_for_none() {
    let Some(typst) = typst() else { return };
    let p = project();
    let src = components_document(
        r#"
#assert.eq(approval-table(none), none)
#assert.eq(revision-history-table(none, "ja"), none)
#assert.eq(author-block(none), none)
#assert.eq(features-list(none, none), none)
#assert.eq(abstract-block(none, "ja"), none)
#assert.eq(index-terms-block(none, "en"), none)
#assert.eq(approval-table(()), none)
"#,
    );
    compile(&typst, &p.root, &src).unwrap();
}

#[test]
fn shared_components_switch_labels_by_lang() {
    let Some(typst) = typst() else { return };
    let p = project();
    let src = components_document(
        r#"
#let entries = ((version: "1", date: "d", author: "a", description: "x"),)
#let shows(content, needle) = assert(repr(content).contains(needle), message: needle + " missing in " + repr(content))
#shows(revision-history-table(entries, "ja"), "改訂履歴")
#shows(revision-history-table(entries, "en"), "Revision History")
#shows(abstract-block("body", "ja"), "概要")
#shows(abstract-block("body", lang: "en"), "Abstract")
#shows(index-terms-block(("k",), "ja"), "キーワード")
#shows(index-terms-block(("k",), "en"), "Index Terms")
#shows(approval-table(((role: "r", name: none),), "ja"), "承認")
#shows(approval-table(((role: "r", name: none),), "en"), "Approval")
#shows(features-list(("a",), "Feat"), "Feat")
"#,
    );
    compile(&typst, &p.root, &src).unwrap();
}

#[test]
fn author_block_shows_every_name_for_each_shape() {
    let Some(typst) = typst() else { return };
    let p = project();
    let src = components_document(
        r#"
#let shows(content, needle) = assert(repr(content).contains(needle), message: needle + " missing")
#shows(author-block("Solo"), "Solo")
#for n in ("A1", "A2") { shows(author-block(("A1", "A2")), n) }
#for n in ("D1", "D2", "Acme", "d@x") {
  shows(author-block(((name: "D1", affiliation: "Acme", email: "d@x"), (name: "D2", affiliation: none, email: none))), n)
}
"#,
    );
    compile(&typst, &p.root, &src).unwrap();
}

#[test]
fn approval_table_has_one_column_per_approver_and_three_rows() {
    let Some(typst) = typst() else { return };
    let p = project();
    let src = components_document(
        r#"
#let t = approval-table(((role: "A", name: "n1"), (role: "B", name: none), (role: "C", name: "n3")))
#let r = repr(t)
#assert(r.contains("columns: (1fr, 1fr, 1fr)"), message: r)
#assert.eq(r.matches("height: 0% + 56.69pt").len(), 3, message: r)
"#,
    );
    compile(&typst, &p.root, &src).unwrap();
}

#[test]
fn param_table_style_takes_overrides_from_style() {
    let Some(typst) = typst() else { return };
    let p = project();
    let src = components_document(
        r##"
#let s = param-table-style(style: (table-header-fill: "#112233", table-stripe-fill: "#445566"))
#assert.eq((s.fill)(0, 0), rgb("#112233"))
#assert.eq((s.fill)(0, 2), rgb("#445566"))
#assert.eq((s.fill)(0, 1), none)
#let d = param-table-style()
#assert.eq((d.fill)(0, 0), table-header-fill)
#table(columns: 2, ..s, [a], [b], [c], [d])
"##,
    );
    compile(&typst, &p.root, &src).unwrap();
}

fn template_document(template: &str, body: &str) -> String {
    format!("#import \"/templates/{template}.typ\": *\n{body}\n")
}

#[test]
fn report_header_shows_doc_id_title_and_date() {
    let Some(typst) = typst() else { return };
    let p = project();
    let src = template_document(
        "report",
        r#"
#let shows(content, needle) = assert(repr(content).contains(needle), message: needle + " missing in " + repr(content))
#let h = report-header(title: "T-title", date: "D-date", doc-id: "DOC-42")
#shows(h, "DOC-42")
#shows(h, "T-title")
#shows(h, "D-date")
#report-header(title: "T", date: "D", doc-id: none)
"#,
    );
    compile(&typst, &p.root, &src).unwrap();
}

#[test]
fn report_figure_caption_is_bold_label_and_italic_text() {
    let Some(typst) = typst() else { return };
    let p = project();
    let src = template_document(
        "report",
        r#"
#let c = figure-caption("Fig.", "3", [cap text])
#let r = repr(c)
#assert(r.contains("strong"), message: r)
#assert(r.contains("Fig."), message: r)
#assert(r.contains("emph"), message: r)
#assert(r.contains("cap text"), message: r)
"#,
    );
    compile(&typst, &p.root, &src).unwrap();
}

#[test]
fn report_compiles_with_a_captioned_image_and_a_striped_table() {
    let Some(typst) = typst() else { return };
    let p = project();
    let src = document(&p, BuiltinTemplate::Report, &full_meta(), "lang: \"en\",");
    let src = format!(
        "{src}\n#figure(image(\"/logo.svg\", width: 3cm), caption: [A logo])\n\n#figure(table(columns: 2, [h1], [h2], [a], [b], [c], [d]), caption: [Tbl])\n"
    );
    compile(&typst, &p.root, &src).unwrap();
}

#[test]
fn design_cover_defaults_to_three_empty_approval_columns() {
    let Some(typst) = typst() else { return };
    let p = project();
    let src = template_document(
        "design",
        r#"
#let r = repr(design-approvals(none, "ja"))
#assert(r.contains("作成"), message: r)
#assert(r.contains("確認"), message: r)
#assert(r.contains("承認"), message: r)
#assert(r.contains("columns: (1fr, 1fr, 1fr)"), message: r)
#let e = repr(design-approvals(none, "en"))
#assert(e.contains("Prepared"), message: e)
#let given = repr(design-approvals(((role: "Only", name: "x"),), "ja"))
#assert(given.contains("Only"), message: given)
#assert(not given.contains("作成"), message: given)
"#,
    );
    compile(&typst, &p.root, &src).unwrap();
}

#[test]
fn design_header_has_doc_id_title_and_page_of_total_and_footer_has_version_and_date() {
    let Some(typst) = typst() else { return };
    let p = project();
    let src = template_document(
        "design",
        r#"
#let shows(content, needle) = assert(repr(content).contains(needle), message: needle + " missing in " + repr(content))
#let h = design-header(title: "T-title", doc-id: "DOC-9")
#shows(h, "DOC-9")
#shows(h, "T-title")
#let f = design-footer(version: "Rev.4", date: "2026-12-01")
#shows(f, "Rev.4")
#shows(f, "2026-12-01")
"#,
    );
    compile(&typst, &p.root, &src).unwrap();
}

#[test]
fn design_compiles_the_d004_example_in_japanese_with_deep_headings() {
    let Some(typst) = typst() else { return };
    let p = project();
    let meta = CoverMeta {
        title: "PIO制御4スイッチ バックブースト電源 アーキテクチャ設計".into(),
        doc_id: Some("BA13918-PWR-ARCH-001".into()),
        version: Some("Rev.4".into()),
        date: Some("2026年12月1日".into()),
        status: Some("ドラフト".into()),
        author: Some(AuthorField::Single("太郎".into())),
        organization: Some("AlphaElements Co., Ltd.".into()),
        logo: Some("logo.svg".into()),
        approvers: Some(
            ["作成", "確認", "承認"]
                .iter()
                .map(|r| Approver {
                    role: (*r).into(),
                    name: (*r == "作成").then(|| "太郎".into()),
                })
                .collect(),
        ),
        revision_history: Some(vec![RevisionEntry {
            version: "Rev.1".into(),
            date: "2026-10-01".into(),
            author: "太郎".into(),
            description: "初版作成".into(),
        }]),
        features: Some(vec!["特長".into()]),
        abstract_text: Some("概要本文".into()),
        index_terms: Some(vec!["電源".into()]),
        ..CoverMeta::default()
    };
    let src = document(&p, BuiltinTemplate::Design, &meta, "")
        .replace("Body with a cite @knuth.", "Body.");
    let src = format!("{src}\n== Two\n\n=== Three\n\n==== Four\n\nBody.\n");
    compile(&typst, &p.root, &src).unwrap();
}

#[test]
fn design_compiles_without_cover_and_toc() {
    let Some(typst) = typst() else { return };
    let p = project();
    let src = document(
        &p,
        BuiltinTemplate::Design,
        &full_meta(),
        "show-cover: false, show-toc: false,",
    );
    compile(&typst, &p.root, &src).unwrap();
}

#[test]
fn report_and_design_compile_with_every_extended_key_set_in_both_languages() {
    let Some(typst) = typst() else { return };
    let p = project();
    for t in [BuiltinTemplate::Report, BuiltinTemplate::Design] {
        for lang in ["lang: \"ja\",", "lang: \"en\","] {
            let src = document(&p, t, &full_meta(), lang);
            compile(&typst, &p.root, &src)
                .unwrap_or_else(|e| panic!("{} / {lang}: {e}", t.file_name()));
        }
    }
}
