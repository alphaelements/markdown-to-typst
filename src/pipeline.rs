//! End-to-end Markdown -> PDF orchestration.
//!
//! Content truth is the Markdown, layout truth is the Typst template, and the
//! intermediate `<slug>.typ` is regenerated on every export. A [`Pipeline`]
//! wires the building blocks of this crate together; the steps, in order:
//!
//! 1. require Typst: the Typst CLI (existence + minimum version), or nothing in
//!    a `bundled-typst` build, whose compiler is part of the binary;
//! 2. resolve the template (creating the built-in ones in
//!    [`PipelineConfig::template_dir`] when missing) and its root-absolute
//!    import path;
//! 3. detect Japanese fonts;
//! 4. pre-render Mermaid blocks to SVG (RAII: the SVGs live until the PDF is
//!    built, then are removed);
//! 5. convert the Markdown to Typst (running the optional
//!    [`PipelineConfig::pre_process`] hook first), prepend the preamble, write
//!    the `.typ` into [`PipelineConfig::output_dir`];
//! 6. `typst compile --root <project_root> <slug>.typ <slug>.pdf` (or the same
//!    compile done in-process by the `bundled` module).
//!
//! `--root <project_root>` is mandatory: image paths and the template import
//! are project-root-absolute, so `template_dir`, `output_dir` and `cache_dir`
//! must live below [`PipelineConfig::project_root`] for a template, a Mermaid
//! SVG or an export to be referenced from the generated file.
//!
//! The `typst: &Path` taken by the `*_with` entry points is the CLI to run. In
//! a `bundled-typst` build it is ignored (there is nothing to spawn); callers
//! of the plain entry points get it from [`deps`], which reports
//! [`deps::BUNDLED_TYPST_PATH`] there.
//!
//! # Example
//!
//! ```no_run
//! use std::path::Path;
//!
//! use markdown_to_typst::pipeline::{Pipeline, PipelineConfig};
//! use markdown_to_typst::template::CoverMeta;
//!
//! let root = Path::new("/project");
//! let templates = root.join("templates");
//! let build = root.join("build");
//! let mut config = PipelineConfig::new(root, &templates, &build, &build);
//! config.meta = CoverMeta {
//!     title: "My document".into(),
//!     ..CoverMeta::default()
//! };
//! let outcome = Pipeline::new(config)
//!     .export_pdf("# Hello\n", "hello")
//!     .unwrap();
//! println!("{}", outcome.pdf_path.display());
//! ```

#[cfg(not(feature = "bundled-typst"))]
use std::io::Read;
use std::path::{Path, PathBuf};
#[cfg(not(feature = "bundled-typst"))]
use std::process::{Command, Stdio};
use std::time::Duration;
#[cfg(not(feature = "bundled-typst"))]
use std::time::Instant;

use anyhow::{bail, Context, Result};

use crate::bundle_layout::{running_page_rule, section_heading, HeaderOptions, PageBreakStyle};
use crate::convert::{markdown_to_typst, ConvertOptions, PreProcess};
use crate::deps::{self, Tool, ToolStatus, Version};
pub use crate::mermaid::MMDC_TIMEOUT;
use crate::mermaid::{convert_mermaid_blocks_with, mermaid_cache_dir, MermaidWarning};
use crate::template::{
    atomic_write, detect_fonts_with_extra, has_rest_sink, prepare_template,
    render_preamble_for_template, typst_import_path, CoverMeta, FontOverride,
};
use crate::types::{FontData, PdfWarning, PdfWarningCode};

/// Longest a single `typst compile` may run. Generous because the first run
/// may build the font cache, but bounded so an offline package fetch (a
/// passthrough block importing `@preview/...`) cannot hang the caller.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::pipeline::TYPST_COMPILE_TIMEOUT;
///
/// assert_eq!(TYPST_COMPILE_TIMEOUT.as_secs(), 120);
/// ```
pub const TYPST_COMPILE_TIMEOUT: Duration = Duration::from_secs(120);

/// Poll interval while waiting for `typst` to exit.
#[cfg(not(feature = "bundled-typst"))]
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// Longest slice of Typst's stderr echoed in an error message.
const STDERR_MAX_CHARS: usize = 4000;

/// Where a [`Pipeline`] reads from and writes to, and how it treats the
/// Markdown.
///
/// All directories must live below `project_root`: Typst is run with
/// `--root <project_root>` and the generated file references the template,
/// images and Mermaid SVGs by root-absolute paths.
///
/// # Examples
///
/// ```
/// use std::path::Path;
/// use markdown_to_typst::pipeline::PipelineConfig;
/// use markdown_to_typst::template::CoverMeta;
///
/// let root = Path::new("/project");
/// let templates = root.join("templates");
/// let build = root.join("build");
/// let mut config = PipelineConfig::new(root, &templates, &build, &build);
/// config.template = Some("report");
/// config.meta = CoverMeta { title: "Quarterly report".into(), ..CoverMeta::default() };
/// config.pre_process = Some(Box::new(|markdown| markdown.replace("DRAFT ", "")));
/// ```
pub struct PipelineConfig<'a> {
    /// Passed to `typst compile --root`. Everything the document references
    /// (images, template, mermaid cache) must live below it.
    pub project_root: &'a Path,
    /// Directory holding the `.typ` templates. Missing built-in templates are
    /// created here on every export; existing files are never overwritten.
    pub template_dir: &'a Path,
    /// Base directory of the Mermaid SVG cache: the SVGs go to
    /// `<cache_dir>/.mermaid-cache` for the duration of one export.
    pub cache_dir: &'a Path,
    /// Directory the generated `<slug>.typ` and `<slug>.pdf` are written to.
    pub output_dir: &'a Path,
    /// Rewrites each Markdown source (one call per document of a bundle)
    /// before conversion; see [`ConvertOptions::pre_process`].
    pub pre_process: Option<PreProcess<'a>>,
    /// Template name, path, or `None` for the default (see
    /// [`prepare_template`]).
    pub template: Option<&'a str>,
    /// Cover page metadata. For a bundle, `meta.title` is the bundle title and
    /// `meta.documents` is replaced by the entry titles.
    pub meta: CoverMeta,
    /// Typst source inserted between the template preamble and the body, for
    /// example an `#import` of an extra helper. It must end with a blank line.
    pub preamble_extra: String,
    /// Longest one `mmdc` invocation may run.
    pub mmdc_timeout: Duration,
    /// Longest the Typst compile may run.
    pub compile_timeout: Duration,
    /// Font files to compile with on top of the fonts Typst finds itself,
    /// for example a bundled Japanese font. Only a `bundled-typst` build uses
    /// them; the external Typst CLI cannot load in-memory fonts.
    pub extra_fonts: Vec<FontData>,
    /// Families that take the place of the detected sans and serif fonts in
    /// the generated `conf.with(...)` call.
    pub font_override: FontOverride,
}

impl<'a> PipelineConfig<'a> {
    /// A config with the default template, no hook and the default timeouts.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::path::Path;
    /// use markdown_to_typst::pipeline::PipelineConfig;
    ///
    /// let root = Path::new("/project");
    /// let templates = root.join("templates");
    /// let build = root.join("build");
    /// let config = PipelineConfig::new(root, &templates, &build, &build);
    /// assert!(config.template.is_none());
    /// assert!(config.preamble_extra.is_empty());
    /// assert!(config.extra_fonts.is_empty());
    /// assert_eq!(config.font_override.sans, None);
    /// ```
    pub fn new(
        project_root: &'a Path,
        template_dir: &'a Path,
        cache_dir: &'a Path,
        output_dir: &'a Path,
    ) -> Self {
        Self {
            project_root,
            template_dir,
            cache_dir,
            output_dir,
            pre_process: None,
            template: None,
            meta: CoverMeta::default(),
            preamble_extra: String::new(),
            mmdc_timeout: MMDC_TIMEOUT,
            compile_timeout: TYPST_COMPILE_TIMEOUT,
            extra_fonts: Vec::new(),
            font_override: FontOverride::default(),
        }
    }
}

/// A finished export.
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use markdown_to_typst::pipeline::{Pipeline, PipelineConfig};
///
/// let root = Path::new("/project");
/// let templates = root.join("templates");
/// let dir = root.join("build");
/// let config = PipelineConfig::new(root, &templates, &dir, &dir);
/// let outcome = Pipeline::new(config).export_pdf("# Hello\n", "hello")?;
/// println!("wrote {}", outcome.pdf_path.display());
/// for warning in &outcome.warnings {
///     eprintln!("{}", warning.message);
/// }
/// # Ok::<(), anyhow::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportOutcome {
    /// The generated Typst file (`<slug>.typ`), regenerated on every export.
    pub typ_path: PathBuf,
    /// The compiled PDF (`<slug>.pdf`).
    pub pdf_path: PathBuf,
    /// Version of the Typst CLI that produced the PDF, when it reported one.
    pub typst_version: Option<Version>,
    /// Every non-fatal problem from every stage, in pipeline order.
    pub warnings: Vec<PdfWarning>,
}

/// One document of a bundle.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::pipeline::BundleEntry;
///
/// let entry = BundleEntry { title: "Overview", level: 1, markdown: "# Overview\n\nText.\n" };
/// assert_eq!(entry.level, 1);
/// ```
#[derive(Debug, Clone, Copy)]
pub struct BundleEntry<'a> {
    /// Shown as the document's section heading, in the table of contents and
    /// (with the others) on the cover. A leading `# <title>` in the Markdown
    /// that repeats it is dropped.
    pub title: &'a str,
    /// Level of that heading: 1 for a top-level document, deeper for a
    /// document nested under others (a document tree). The document's own
    /// headings sit below it.
    pub level: usize,
    /// Markdown source of the document.
    pub markdown: &'a str,
}

/// A piece of the body: Markdown, optionally under a section heading.
#[derive(Debug, Clone, Copy)]
struct Section<'a> {
    /// `Some`: the section starts with this heading, on `level`, and its own
    /// headings sit one level below it. `None`: the Markdown is converted as
    /// is.
    heading: Option<&'a str>,
    /// Level of `heading` (unused without one).
    level: usize,
    markdown: &'a str,
}

/// The external tools one export runs: Typst (the CLI to spawn; ignored in a
/// `bundled-typst` build) and the optional `mmdc`.
#[derive(Clone, Copy)]
struct Tools<'t> {
    typst: &'t Path,
    mmdc: Option<&'t Path>,
}

/// Markdown -> PDF export with the settings of one [`PipelineConfig`].
///
/// A pipeline is cheap to build; create one per export or reuse it for several
/// (each export regenerates its own files).
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use markdown_to_typst::pipeline::{Pipeline, PipelineConfig};
///
/// let root = Path::new("/project");
/// let templates = root.join("templates");
/// let dir = root.join("build");
/// let config = PipelineConfig::new(root, &templates, &dir, &dir);
/// let mut pipeline = Pipeline::new(config);
/// pipeline.export_pdf("# One\n", "one")?;
/// pipeline.export_pdf("# Two\n", "two")?;
/// # Ok::<(), anyhow::Error>(())
/// ```
pub struct Pipeline<'a> {
    config: PipelineConfig<'a>,
}

impl<'a> Pipeline<'a> {
    /// Wraps `config`; nothing is read or written until an export runs.
    pub fn new(config: PipelineConfig<'a>) -> Self {
        Self { config }
    }

    /// Exports one document, using the Typst / mmdc found through [`deps`]
    /// (env override, then `PATH`).
    ///
    /// A missing or too-old Typst is an error whose message carries the
    /// install instructions. A missing or unusable `mmdc` is not: the Mermaid
    /// blocks stay code blocks and a warning is returned.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use std::path::Path;
    /// use markdown_to_typst::pipeline::{Pipeline, PipelineConfig};
    ///
    /// let root = Path::new("/project");
    /// let templates = root.join("templates");
    /// let dir = root.join("build");
    /// let outcome = Pipeline::new(PipelineConfig::new(root, &templates, &dir, &dir))
    ///     .export_pdf("# Hello\n", "hello")?;
    /// assert!(outcome.pdf_path.ends_with("hello.pdf"));
    /// # Ok::<(), anyhow::Error>(())
    /// ```
    pub fn export_pdf(&mut self, markdown: &str, slug: &str) -> Result<ExportOutcome> {
        run_with_detected_tools(|typst, mmdc| self.export_pdf_with(markdown, slug, typst, mmdc))
    }

    /// [`export_pdf`](Self::export_pdf) with explicit tool locations
    /// (`mmdc == None` leaves Mermaid blocks as code blocks).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use std::path::Path;
    /// use markdown_to_typst::pipeline::{Pipeline, PipelineConfig};
    ///
    /// let root = Path::new("/project");
    /// let templates = root.join("templates");
    /// let dir = root.join("build");
    /// let mut pipeline = Pipeline::new(PipelineConfig::new(root, &templates, &dir, &dir));
    /// // Pin the Typst CLI and skip Mermaid rendering.
    /// let outcome = pipeline.export_pdf_with("# Hello\n", "hello", Path::new("/usr/bin/typst"), None)?;
    /// # let _ = outcome;
    /// # Ok::<(), anyhow::Error>(())
    /// ```
    pub fn export_pdf_with(
        &mut self,
        markdown: &str,
        slug: &str,
        typst: &Path,
        mmdc: Option<&Path>,
    ) -> Result<ExportOutcome> {
        let sections = [Section {
            heading: None,
            level: 1,
            markdown,
        }];
        // A single document has no sections to separate and keeps the
        // template's own header and footer.
        self.run(
            &sections,
            slug,
            self.config.meta.clone(),
            PageBreakStyle::default(),
            None,
            Tools { typst, mmdc },
        )
    }

    /// Exports several documents as one PDF: cover (bundle title + document
    /// list), one table of contents covering every document, and each
    /// document under its own heading, separated as `page_break_style` says.
    /// `header: Some` gives the body pages a running header / footer replacing
    /// the template's own. Tools are found like [`export_pdf`](Self::export_pdf).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use std::path::Path;
    /// use markdown_to_typst::bundle_layout::{HeaderOptions, PageBreakStyle};
    /// use markdown_to_typst::pipeline::{BundleEntry, Pipeline, PipelineConfig};
    /// use markdown_to_typst::template::CoverMeta;
    ///
    /// let root = Path::new("/project");
    /// let templates = root.join("templates");
    /// let dir = root.join("build");
    /// let mut config = PipelineConfig::new(root, &templates, &dir, &dir);
    /// config.meta = CoverMeta { title: "Handbook".into(), ..CoverMeta::default() };
    /// let entries = [
    ///     BundleEntry { title: "Intro", level: 1, markdown: "# Intro\n\nHello.\n" },
    ///     BundleEntry { title: "Setup", level: 1, markdown: "## Steps\n\n1. Install\n" },
    /// ];
    /// let outcome = Pipeline::new(config).export_bundle(
    ///     &entries,
    ///     "handbook",
    ///     PageBreakStyle::Break,
    ///     Some(HeaderOptions::default()),
    /// )?;
    /// println!("{}", outcome.pdf_path.display());
    /// # Ok::<(), anyhow::Error>(())
    /// ```
    pub fn export_bundle(
        &mut self,
        entries: &[BundleEntry<'_>],
        slug: &str,
        page_break_style: PageBreakStyle,
        header: Option<HeaderOptions>,
    ) -> Result<ExportOutcome> {
        run_with_detected_tools(|typst, mmdc| {
            self.export_bundle_with(entries, slug, page_break_style, header, typst, mmdc)
        })
    }

    /// [`export_bundle`](Self::export_bundle) with explicit tool locations.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use std::path::Path;
    /// use markdown_to_typst::bundle_layout::PageBreakStyle;
    /// use markdown_to_typst::pipeline::{BundleEntry, Pipeline, PipelineConfig};
    ///
    /// let root = Path::new("/project");
    /// let templates = root.join("templates");
    /// let dir = root.join("build");
    /// let mut pipeline = Pipeline::new(PipelineConfig::new(root, &templates, &dir, &dir));
    /// let entries = [BundleEntry { title: "Only", level: 1, markdown: "Body\n" }];
    /// pipeline.export_bundle_with(
    ///     &entries,
    ///     "only",
    ///     PageBreakStyle::default(),
    ///     None,
    ///     Path::new("/usr/bin/typst"),
    ///     None,
    /// )?;
    /// # Ok::<(), anyhow::Error>(())
    /// ```
    pub fn export_bundle_with(
        &mut self,
        entries: &[BundleEntry<'_>],
        slug: &str,
        page_break_style: PageBreakStyle,
        header: Option<HeaderOptions>,
        typst: &Path,
        mmdc: Option<&Path>,
    ) -> Result<ExportOutcome> {
        let mut meta = self.config.meta.clone();
        meta.documents = entries.iter().map(|e| e.title.to_string()).collect();
        let sections: Vec<Section<'_>> = entries
            .iter()
            .map(|e| Section {
                heading: Some(e.title),
                level: e.level,
                markdown: e.markdown,
            })
            .collect();
        self.run(
            &sections,
            slug,
            meta,
            page_break_style,
            header,
            Tools { typst, mmdc },
        )
    }

    fn run(
        &mut self,
        sections: &[Section<'_>],
        slug: &str,
        meta: CoverMeta,
        page_break_style: PageBreakStyle,
        header: Option<HeaderOptions>,
        tools: Tools<'_>,
    ) -> Result<ExportOutcome> {
        validate_slug(slug)?;
        let config = &mut self.config;
        let mut warnings = Vec::new();

        let template = prepare_template(
            config.template_dir,
            config.project_root,
            config.template,
            &[],
        )?;
        let import_path = typst_import_path(config.project_root, &template.path)?;

        let fonts = detect_fonts_with_extra(tools.typst, &config.extra_fonts)?
            .with_override(&config.font_override);
        if let Some(message) = fonts.missing_warning() {
            warnings.push(PdfWarning::new(
                PdfWarningCode::JapaneseFontMissing,
                message,
            ));
        }

        let mut body = String::new();
        if let Some(header) = header {
            body.push_str(&running_page_rule(
                header,
                &meta.title,
                meta.date.as_deref(),
            ));
        }
        let mermaid_cache = mermaid_cache_dir(config.cache_dir);
        // Held until the PDF is built; Drop removes the generated SVGs.
        let mut mermaid_outputs = Vec::with_capacity(sections.len());
        for section in sections {
            let mermaid = convert_mermaid_blocks_with(
                section.markdown,
                &mermaid_cache,
                tools.mmdc,
                config.mmdc_timeout,
            );
            warnings.extend(mermaid.warnings.iter().map(mermaid_warning));

            let mut options = ConvertOptions::new(config.project_root);
            options.pre_process = config
                .pre_process
                .as_mut()
                .map(|hook| -> PreProcess<'_> { Box::new(move |md: &str| hook(md)) });
            if let Some(title) = section.heading {
                body.push_str(&section_heading(title, section.level, page_break_style));
                options.section_title = Some(title);
                options.section_level = section.level;
            }
            let converted = markdown_to_typst(&mermaid.markdown, &mut options);
            warnings.extend(converted.warnings);
            body.push_str(&converted.typst);
            mermaid_outputs.push(mermaid);
        }

        let template_source = std::fs::read_to_string(&template.path)
            .with_context(|| format!("Failed to read template {}", template.path.display()))?;
        let cover = meta.clone().restrict_to_template(&template_source);
        warnings.extend(outdated_template_warnings(
            &meta,
            &cover,
            &template.path,
            config.template_dir,
        ));
        if !has_rest_sink(&template_source) {
            warnings.push(no_rest_warning(&template.path));
        }

        let source = format!(
            "{}{}{}",
            render_preamble_for_template(&import_path, &cover, &fonts, &template_source),
            config.preamble_extra,
            body
        );

        std::fs::create_dir_all(config.output_dir)
            .with_context(|| format!("Failed to create {}", config.output_dir.display()))?;
        let typ_path = config.output_dir.join(format!("{slug}.typ"));
        let pdf_path = config.output_dir.join(format!("{slug}.pdf"));
        atomic_write(&typ_path, source.as_bytes())
            .with_context(|| format!("Failed to write {}", typ_path.display()))?;

        // A failed compile must not leave an earlier export looking current.
        // NotFound is the normal case.
        match std::fs::remove_file(&pdf_path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("Failed to remove stale {}", pdf_path.display()))
            }
        }

        compile(
            tools.typst,
            config.project_root,
            &typ_path,
            &pdf_path,
            config.compile_timeout,
            &config.extra_fonts,
        )?;

        // Explicit so a cleanup failure is not silently lost; the PDF is
        // already built, so it is a warning-grade problem, not an export
        // failure. The Drop would retry, but it cannot report.
        for mermaid in &mut mermaid_outputs {
            if let Err(e) = mermaid.cleanup() {
                warnings.push(
                    PdfWarning::new(
                        PdfWarningCode::MermaidUnavailable,
                        "temporary Mermaid SVG files could not be removed",
                    )
                    .with_detail(e.to_string()),
                );
            }
        }

        Ok(ExportOutcome {
            typ_path,
            pdf_path,
            typst_version: None,
            warnings,
        })
    }
}

/// Warnings for the cover fields `wanted` that the template's `conf` could
/// not take (`kept` is `wanted` restricted to what `conf` declares).
fn outdated_template_warnings(
    wanted: &CoverMeta,
    kept: &CoverMeta,
    template: &Path,
    template_dir: &Path,
) -> Vec<PdfWarning> {
    let mut warnings = Vec::new();
    if kept.documents.is_empty() && !wanted.documents.is_empty() {
        warnings.push(
            PdfWarning::new(
                PdfWarningCode::TemplateOutdated,
                format!(
                    "the template's `conf` does not declare `documents`, so the cover page lacks \
                     the document list; add the parameter, or delete the generated template from \
                     {} to get the current one",
                    template_dir.display()
                ),
            )
            .with_detail(template.display().to_string()),
        );
    }

    let dropped: Vec<&str> = [
        ("doc-id", &wanted.doc_id, &kept.doc_id),
        ("version", &wanted.version, &kept.version),
        ("status", &wanted.status, &kept.status),
        ("organization", &wanted.organization, &kept.organization),
    ]
    .into_iter()
    .filter(|(_, wanted, kept)| wanted.is_some() && kept.is_none())
    .map(|(name, _, _)| name)
    .collect();
    if !dropped.is_empty() {
        warnings.push(
            PdfWarning::new(
                PdfWarningCode::TemplateOutdated,
                format!(
                    "the template's `conf` does not declare {}, so the cover page lacks {}; add \
                     the parameter(s), or delete the generated template from {} to get the \
                     current one",
                    dropped.join(", "),
                    if dropped.len() == 1 { "it" } else { "them" },
                    template_dir.display(),
                ),
            )
            .with_detail(template.display().to_string()),
        );
    }
    warnings
}

/// Message of `W_DOC_007`.
const NO_REST_MESSAGE: &str = "テンプレートに ..rest パラメータがありません。新しいフロントマターキーが無視されます。テンプレートを更新してください";

/// The template's `conf` cannot absorb keys it does not declare, so newer
/// front matter keys never reach it.
fn no_rest_warning(template: &Path) -> PdfWarning {
    PdfWarning::new(PdfWarningCode::TemplateNoRest, NO_REST_MESSAGE)
        .with_detail(template.display().to_string())
}

/// Finds Typst (required) and mmdc (optional) and hands them to `run`.
fn run_with_detected_tools(
    run: impl FnOnce(&Path, Option<&Path>) -> Result<ExportOutcome>,
) -> Result<ExportOutcome> {
    let typst = deps::require(Tool::Typst)?;
    let (mmdc, mmdc_problem) = match deps::detect(Tool::Mmdc) {
        ToolStatus::Found { path, .. } => (Some(path), None),
        ToolStatus::NotFound => (None, None),
        status => (
            None,
            Some(
                deps::DepError {
                    tool: Tool::Mmdc,
                    status,
                }
                .to_string(),
            ),
        ),
    };
    let mut outcome = run(&typst.path, mmdc.as_deref())?;
    outcome.typst_version = typst.version;
    if let Some(problem) = mmdc_problem {
        // Replace the generic "not found" text the Mermaid stage produced for
        // this case with the real reason (too old / not runnable).
        for warning in &mut outcome.warnings {
            if warning.code == PdfWarningCode::MermaidUnavailable {
                warning.message = format!("Mermaid diagrams left as code blocks. {problem}");
            }
        }
    }
    Ok(outcome)
}

/// A slug becomes a file stem inside the output directory: it must not be able
/// to name anything else.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::pipeline::validate_slug;
///
/// assert!(validate_slug("quarterly-report").is_ok());
/// assert!(validate_slug("../escape").is_err());
/// assert!(validate_slug(".hidden").is_err());
/// assert!(validate_slug("  ").is_err());
/// ```
pub fn validate_slug(slug: &str) -> Result<()> {
    let bad = slug.trim().is_empty()
        || slug.starts_with('.')
        || slug.contains(['/', '\\', '\0'])
        || slug.chars().any(char::is_control);
    if bad {
        bail!(
            "Invalid document slug {slug:?}: it must be a non-empty file name without path \
             separators and not starting with '.'"
        );
    }
    Ok(())
}

fn mermaid_warning(warning: &MermaidWarning) -> PdfWarning {
    match warning {
        MermaidWarning::MmdcNotFound { blocks } => {
            PdfWarning::new(PdfWarningCode::MermaidUnavailable, warning.to_string())
                .with_detail(format!("{blocks} block(s)"))
        }
        // `mmdc` rejected the diagram (its stderr, which names the syntax
        // problem, is in the message) or timed out.
        MermaidWarning::RenderFailed { index, .. } => {
            PdfWarning::new(PdfWarningCode::MermaidSyntaxError, warning.to_string())
                .with_detail(format!("mermaid block #{index}"))
        }
    }
}

/// Stack of the thread the bundled compiler runs on. Typst recurses deeply
/// while laying out nested content; a spawned thread's default stack is much
/// smaller than the main thread's, so it is sized explicitly.
#[cfg(feature = "bundled-typst")]
const COMPILE_STACK_BYTES: usize = 64 * 1024 * 1024;

/// Compiles `input` (the generated `.typ`, below `root`) to `output` with the
/// compiler built into the binary; Typst's own diagnostics (file, line,
/// message) are returned on failure. `_typst` is unused: see
/// the module docs.
#[cfg(feature = "bundled-typst")]
fn compile(
    _typst: &Path,
    root: &Path,
    input: &Path,
    output: &Path,
    timeout: Duration,
    extra_fonts: &[FontData],
) -> Result<()> {
    let source = std::fs::read_to_string(input)
        .with_context(|| format!("Failed to read {}", input.display()))?;
    // Root-absolute, so relative references inside the document resolve from
    // the same directory they did for the CLI.
    let main_path = typst_import_path(root, input)?;
    let root = root.to_path_buf();
    // Built here so a bad font file fails the export before the compiler
    // thread starts, and so an export without extra fonts keeps using the
    // process-wide store.
    let store = if extra_fonts.is_empty() {
        None
    } else {
        Some(crate::bundled::font_store_with_extra(extra_fonts)?)
    };

    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("typst-compile".into())
        .stack_size(COMPILE_STACK_BYTES)
        .spawn(move || {
            // The receiver is gone only after a timeout, when nobody wants
            // the result any more.
            let result = match &store {
                Some(store) => {
                    crate::bundled::compile_pdf_with_fonts(&source, &main_path, &root, store)
                }
                None => crate::bundled::compile_pdf(&source, &main_path, &root),
            };
            let _ = tx.send(result);
        })
        .context("Failed to start the Typst compiler thread")?;
    let pdf = match rx.recv_timeout(timeout) {
        Ok(result) => result.map_err(|diagnostics| {
            anyhow::anyhow!(
                "Typst compilation failed; no PDF was produced.{}",
                quote_stderr(&format!("{diagnostics:#}"))
            )
        })?,
        // The thread cannot be cancelled; it ends on its own and its result
        // is dropped.
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => bail!(
            "Typst compilation timed out after {}s; no PDF was produced.",
            timeout.as_secs_f32()
        ),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            bail!("The Typst compiler crashed; no PDF was produced.")
        }
    };
    atomic_write(output, &pdf).with_context(|| format!("Failed to write {}", output.display()))
}

/// `typst compile --root <root> <input> <output>`; Typst's own diagnostics
/// (file, line, message) are returned verbatim on failure.
#[cfg(not(feature = "bundled-typst"))]
fn compile(
    typst: &Path,
    root: &Path,
    input: &Path,
    output: &Path,
    timeout: Duration,
    _extra_fonts: &[FontData],
) -> Result<()> {
    let mut child = Command::new(typst)
        .arg("compile")
        .arg("--root")
        .arg(root)
        .arg(input)
        .arg(output)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Failed to start {}", typst.display()))?;

    // Drain stderr concurrently so a chatty compile cannot block on a full pipe.
    let mut stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stderr.as_mut() {
            // A read error only means less of stderr is quoted in the error.
            let _ = pipe.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait().context("Failed to wait for typst")? {
            Some(status) => break Some(status),
            None if Instant::now() >= deadline => {
                // Kill/reap failures only matter if the process lingers; the
                // timeout error below is what the caller needs.
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            None => std::thread::sleep(POLL_INTERVAL),
        }
    };
    let Some(status) = status else {
        // Not joined: a grandchild that inherited the pipe could keep it open
        // and turn the timeout into a hang. The detached reader ends when the
        // pipe closes.
        bail!(
            "`typst compile` timed out after {}s; no PDF was produced.",
            timeout.as_secs_f32()
        );
    };
    // Ends once typst (and any grandchildren) close stderr.
    let stderr_text = reader.join().unwrap_or_default();
    if !status.success() {
        bail!(
            "`typst compile` failed ({status}); no PDF was produced.{}",
            quote_stderr(&stderr_text)
        );
    }
    if !output.is_file() {
        bail!(
            "`typst compile` reported success but {} was not created",
            output.display()
        );
    }
    Ok(())
}

/// Typst's diagnostics (its stderr, or the bundled compiler's equivalent) as an
/// error-message suffix, truncated to [`STDERR_MAX_CHARS`].
fn quote_stderr(stderr: &str) -> String {
    let text = stderr.trim();
    if text.is_empty() {
        return String::new();
    }
    let shown: String = text.chars().take(STDERR_MAX_CHARS).collect();
    let ellipsis = if text.chars().count() > STDERR_MAX_CHARS {
        "\n..."
    } else {
        ""
    };
    format!("\n{shown}{ellipsis}")
}

#[cfg(all(test, unix, not(feature = "bundled-typst")))]
mod tests {
    use super::*;
    use crate::test_support::write_executable_script;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// A shell script standing in for `typst`. `fonts` prints
    /// `font_lines`; `compile` runs `compile_body` with `$@` being the
    /// arguments after `compile`.
    fn fake_typst(dir: &Path, font_lines: &str, compile_body: &str) -> PathBuf {
        let path = dir.join("fake-typst");
        let script = format!(
            "case \"$1\" in\n  fonts) printf '%s\\n' '{font_lines}' ;;\n  compile) shift\n{compile_body}\n ;;\nesac\n"
        );
        write_executable_script(&path, &script);
        path
    }

    /// `compile` body: log args, then write the PDF (last argument).
    const OK_COMPILE: &str =
        "echo \"$@\" > \"$LOG\"; for last; do :; done; echo '%PDF-fake' > \"$last\"";

    struct Fixture {
        _tmp: tempfile::TempDir,
        root: PathBuf,
        templates: PathBuf,
        out: PathBuf,
        bin: PathBuf,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("project");
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        Fixture {
            templates: root.join("tpl"),
            out: root.join("build/out"),
            root,
            bin,
            _tmp: tmp,
        }
    }

    impl Fixture {
        fn config(&self) -> PipelineConfig<'_> {
            let mut config = PipelineConfig::new(&self.root, &self.templates, &self.out, &self.out);
            config.meta = CoverMeta {
                title: "Doc".into(),
                ..CoverMeta::default()
            };
            config
        }

        fn mermaid_cache(&self) -> PathBuf {
            mermaid_cache_dir(&self.out)
        }

        /// Compile body that logs args to `<bin>/args.log`.
        fn logging_compile(&self) -> String {
            OK_COMPILE.replace("$LOG", &self.bin.join("args.log").display().to_string())
        }

        /// A fake typst that reports a Japanese font and logs its arguments.
        fn typst(&self) -> PathBuf {
            fake_typst(&self.bin, "Noto Sans CJK JP", &self.logging_compile())
        }
    }

    fn export(
        f: &Fixture,
        slug: &str,
        markdown: &str,
        typst: &Path,
        mmdc: Option<&Path>,
    ) -> Result<ExportOutcome> {
        Pipeline::new(f.config()).export_pdf_with(markdown, slug, typst, mmdc)
    }

    #[test]
    fn writes_typ_and_runs_compile_with_root() {
        let f = fixture();
        let typst = f.typst();
        let outcome = export(&f, "my-doc", "# Title\n\nbody\n", &typst, None).expect("export");

        assert_eq!(outcome.typ_path, f.out.join("my-doc.typ"));
        assert_eq!(outcome.pdf_path, f.out.join("my-doc.pdf"));
        assert!(outcome.pdf_path.is_file());
        assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);

        let typ = std::fs::read_to_string(&outcome.typ_path).unwrap();
        assert!(
            typ.starts_with("#import \"/tpl/default.typ\": conf\n#show: conf.with("),
            "{typ}"
        );
        assert!(typ.contains("= Title"), "{typ}");

        let args = std::fs::read_to_string(f.bin.join("args.log")).unwrap();
        assert_eq!(
            args.trim(),
            format!(
                "--root {} {} {}",
                f.root.display(),
                outcome.typ_path.display(),
                outcome.pdf_path.display()
            )
        );
    }

    #[test]
    fn builtin_templates_are_created_in_the_template_dir() {
        let f = fixture();
        export(&f, "d", "x\n", &f.typst(), None).unwrap();
        assert!(f.templates.join("default.typ").is_file());
        assert!(!f.root.join(".handoff").exists());
    }

    #[test]
    fn typ_is_regenerated_on_every_export() {
        let f = fixture();
        let typst = f.typst();
        export(&f, "d", "first version\n", &typst, None).unwrap();
        let out = export(&f, "d", "second version\n", &typst, None).unwrap();
        let typ = std::fs::read_to_string(out.typ_path).unwrap();
        assert!(typ.contains("second version") && !typ.contains("first version"));
    }

    #[test]
    fn pre_process_hook_rewrites_the_markdown_and_preamble_extra_follows_the_preamble() {
        let f = fixture();
        let typst = f.typst();
        let mut config = f.config();
        config.pre_process = Some(Box::new(|md| md.replace("SECRET", "shown")));
        config.preamble_extra = "#let extra = 1\n\n".into();
        let out = Pipeline::new(config)
            .export_pdf_with("SECRET text\n", "d", &typst, None)
            .unwrap();
        let typ = std::fs::read_to_string(out.typ_path).unwrap();
        assert!(
            typ.contains("shown text") && !typ.contains("SECRET"),
            "{typ}"
        );
        let extra = typ.find("#let extra = 1\n\n").expect("extra in typ");
        let preamble_end = typ.find(")\n\n").expect("preamble end");
        assert!(preamble_end < extra && extra < typ.find("shown text").unwrap());
    }

    #[test]
    fn pre_process_hook_runs_once_per_bundle_entry() {
        let f = fixture();
        let typst = f.typst();
        let mut calls = 0;
        {
            let mut config = f.config();
            config.pre_process = Some(Box::new(|md| {
                calls += 1;
                md.to_string()
            }));
            let entries = [
                BundleEntry {
                    level: 1,
                    title: "A",
                    markdown: "a",
                },
                BundleEntry {
                    level: 1,
                    title: "B",
                    markdown: "b",
                },
            ];
            Pipeline::new(config)
                .export_bundle_with(&entries, "b", PageBreakStyle::default(), None, &typst, None)
                .unwrap();
        }
        assert_eq!(calls, 2);
    }

    #[test]
    fn rejects_slugs_that_could_escape_the_output_dir() {
        let f = fixture();
        let typst = fake_typst(&f.bin, "x", &f.logging_compile());
        for slug in ["", "  ", "a/b", "..", "../x", ".hidden", "a\\b", "a\nb"] {
            let err = export(&f, slug, "x", &typst, None)
                .expect_err(&format!("slug {slug:?} must be rejected"));
            assert!(err.to_string().contains("Invalid document slug"), "{err}");
        }
        assert!(!f.out.exists(), "nothing may be written");
    }

    #[test]
    fn compile_failure_returns_typst_diagnostics_and_leaves_no_pdf() {
        let f = fixture();
        let ok = f.typst();
        let first = export(&f, "d", "ok\n", &ok, None).unwrap();
        assert!(first.pdf_path.is_file());

        let failing = fake_typst(
            &f.bin,
            "Noto Sans CJK JP",
            "echo 'error: unknown variable: foo' >&2; echo '  --> d.typ:12:3' >&2; exit 1",
        );
        let err = export(&f, "d", "bad\n", &failing, None).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("unknown variable: foo"), "{msg}");
        assert!(msg.contains("d.typ:12:3"), "{msg}");
        assert!(!first.pdf_path.exists(), "stale PDF must be removed");
    }

    #[test]
    fn compile_timeout_is_reported() {
        let f = fixture();
        let slow = fake_typst(&f.bin, "Noto Sans CJK JP", "sleep 5");
        let mut config = f.config();
        config.compile_timeout = Duration::from_millis(200);
        let started = Instant::now();
        let err = Pipeline::new(config)
            .export_pdf_with("x\n", "d", &slow, None)
            .unwrap_err();
        assert!(err.to_string().contains("timed out"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn success_without_output_file_is_an_error() {
        let f = fixture();
        let liar = fake_typst(&f.bin, "Noto Sans CJK JP", "exit 0");
        let err = export(&f, "d", "x\n", &liar, None).unwrap_err();
        assert!(err.to_string().contains("was not created"), "{err}");
    }

    #[test]
    fn missing_japanese_font_is_a_warning_not_an_error() {
        let f = fixture();
        let typst = fake_typst(&f.bin, "DejaVu Sans", &f.logging_compile());
        let out = export(&f, "d", "x\n", &typst, None).unwrap();
        let codes: Vec<_> = out.warnings.iter().map(|w| w.code).collect();
        assert_eq!(codes, [PdfWarningCode::JapaneseFontMissing]);
    }

    #[test]
    fn unknown_template_is_an_error_before_anything_is_written() {
        let f = fixture();
        let typst = f.typst();
        let mut config = f.config();
        config.template = Some("nope");
        let err = Pipeline::new(config)
            .export_pdf_with("x\n", "d", &typst, None)
            .unwrap_err();
        assert!(err.to_string().contains("nope"), "{err}");
        assert!(!f.out.exists());
    }

    #[test]
    fn template_outside_project_root_is_an_error() {
        let f = fixture();
        let typst = f.typst();
        let outside = f.bin.join("t.typ");
        std::fs::write(&outside, "#let conf(..a, body) = body").unwrap();
        let spec = outside.display().to_string();
        let mut config = f.config();
        config.template = Some(&spec);
        let err = Pipeline::new(config)
            .export_pdf_with("x\n", "d", &typst, None)
            .unwrap_err();
        assert!(err.to_string().contains("outside the Typst root"), "{err}");
    }

    #[test]
    fn missing_mmdc_keeps_mermaid_as_code_and_warns() {
        let f = fixture();
        let md = "```mermaid\nflowchart TD\n A-->B\n```\n";
        let out = export(&f, "d", md, &f.typst(), None).unwrap();
        let codes: Vec<_> = out.warnings.iter().map(|w| w.code).collect();
        assert_eq!(codes, [PdfWarningCode::MermaidUnavailable]);
        let typ = std::fs::read_to_string(out.typ_path).unwrap();
        assert!(typ.contains("flowchart TD"), "{typ}");
    }

    /// `mmdc` stand-in: writes a tiny SVG to the `-o` target.
    fn fake_mmdc(dir: &Path, succeed: bool) -> PathBuf {
        let path = dir.join("fake-mmdc");
        let body = if succeed {
            "while [ $# -gt 0 ]; do [ \"$1\" = -o ] && out=\"$2\"; shift; done\n\
             echo '<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"/>' > \"$out\""
        } else {
            "echo 'Parse error on line 2' >&2; exit 1"
        };
        write_executable_script(&path, &format!("{body}\n"));
        path
    }

    #[test]
    fn mermaid_svg_exists_during_compile_and_is_removed_after() {
        let f = fixture();
        let seen = f.bin.join("seen.log");
        // While compiling, record the cache dir listing.
        let body = format!(
            "ls '{}' > '{}'; {}",
            f.mermaid_cache().display(),
            seen.display(),
            f.logging_compile()
        );
        let typst = fake_typst(&f.bin, "Noto Sans CJK JP", &body);
        let mmdc = fake_mmdc(&f.bin, true);
        let md = "```mermaid\nflowchart TD\n A-->B\n```\n";
        let out = export(&f, "d", md, &typst, Some(&mmdc)).unwrap();
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);

        let during = std::fs::read_to_string(&seen).unwrap();
        assert!(
            during.contains(".svg"),
            "svg must exist at compile: {during:?}"
        );
        let typ = std::fs::read_to_string(&out.typ_path).unwrap();
        assert!(typ.contains("image(\"/build/out/.mermaid-cache/"), "{typ}");
        assert!(
            !f.mermaid_cache().exists(),
            "SVG cache must be cleaned after export"
        );
    }

    #[test]
    fn mermaid_svg_is_removed_when_compile_fails() {
        let f = fixture();
        let typst = fake_typst(&f.bin, "Noto Sans CJK JP", "exit 1");
        let mmdc = fake_mmdc(&f.bin, true);
        let md = "```mermaid\nflowchart TD\n A-->B\n```\n";
        export(&f, "d", md, &typst, Some(&mmdc)).unwrap_err();
        assert!(!f.mermaid_cache().exists());
    }

    #[test]
    fn mermaid_syntax_error_becomes_structured_warning_and_code_block() {
        let f = fixture();
        let mmdc = fake_mmdc(&f.bin, false);
        let md = "```mermaid\nnot a diagram\n```\n";
        let out = export(&f, "d", md, &f.typst(), Some(&mmdc)).unwrap();
        assert_eq!(out.warnings.len(), 1);
        assert_eq!(out.warnings[0].code, PdfWarningCode::MermaidSyntaxError);
        assert!(out.warnings[0].message.contains("Parse error"));
        let typ = std::fs::read_to_string(out.typ_path).unwrap();
        assert!(typ.contains("not a diagram"), "{typ}");
    }

    #[test]
    fn converter_warnings_are_merged_after_mermaid_warnings() {
        let f = fixture();
        let md = "```mermaid\nA-->B\n```\n\n![x](missing.png)\n";
        let out = export(&f, "d", md, &f.typst(), None).unwrap();
        let codes: Vec<_> = out.warnings.iter().map(|w| w.code).collect();
        assert_eq!(
            codes,
            [
                PdfWarningCode::MermaidUnavailable,
                PdfWarningCode::ImageNotFound
            ]
        );
    }

    #[test]
    fn mermaid_warning_mapping_carries_detail() {
        let w = mermaid_warning(&MermaidWarning::RenderFailed {
            index: 2,
            reason: "boom".into(),
        });
        assert_eq!(w.code, PdfWarningCode::MermaidSyntaxError);
        assert_eq!(w.detail.as_deref(), Some("mermaid block #2"));
        assert!(w.message.contains("boom"));
    }

    // -- bundle ---------------------------------------------------------

    fn bundle_config(f: &Fixture) -> PipelineConfig<'_> {
        let mut config = f.config();
        config.meta = CoverMeta {
            title: "Release Pack".into(),
            ..CoverMeta::default()
        };
        config
    }

    fn export_bundle(
        f: &Fixture,
        slug: &str,
        entries: &[BundleEntry<'_>],
        style: PageBreakStyle,
        header: Option<HeaderOptions>,
        mmdc: Option<&Path>,
    ) -> Result<ExportOutcome> {
        Pipeline::new(bundle_config(f)).export_bundle_with(
            entries,
            slug,
            style,
            header,
            &f.typst(),
            mmdc,
        )
    }

    #[test]
    fn bundle_is_one_typ_with_cover_list_page_breaks_and_titled_sections() {
        let f = fixture();
        let entries = [
            BundleEntry {
                level: 1,
                title: "Alpha",
                markdown: "# Alpha\n\nfirst body\n\n## Part\n",
            },
            BundleEntry {
                level: 1,
                title: "Beta \"B\"",
                markdown: "---\nid: x\n---\n# Beta \"B\"\n\nsecond body\n",
            },
        ];
        let out = export_bundle(
            &f,
            "bundle-pack",
            &entries,
            PageBreakStyle::default(),
            None,
            None,
        )
        .expect("bundle");

        assert_eq!(out.pdf_path, f.out.join("bundle-pack.pdf"));
        assert!(out.pdf_path.is_file());
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);

        let typ = std::fs::read_to_string(&out.typ_path).unwrap();
        assert!(typ.contains("  title: \"Release Pack\",\n"), "{typ}");
        assert!(
            typ.contains("  documents: (\"Alpha\", \"Beta \\\"B\\\"\", ),\n"),
            "{typ}"
        );
        let body = typ.split(")\n\n").nth(1).expect("body after preamble");
        assert_eq!(body.matches("#pagebreak(weak: true)").count(), 2, "{typ}");
        let alpha = body
            .find("#heading(level: 1)[#\"Alpha\"] <")
            .expect("alpha");
        let beta = body
            .find("#heading(level: 1)[#\"Beta \\\"B\\\"\"] <")
            .expect("beta");
        assert!(alpha < beta);
        assert!(body.contains("first body") && body.contains("second body"));
        assert!(body.lines().any(|l| l == "== Part"), "{typ}");
        assert!(
            !body.contains("= Alpha\n") && !body.contains("= Beta"),
            "{typ}"
        );
        assert!(body.find("first body").unwrap() < beta, "{typ}");
        assert!(beta < body.find("second body").unwrap(), "{typ}");
        let args = std::fs::read_to_string(f.bin.join("args.log")).unwrap();
        assert_eq!(args.lines().count(), 1, "{args}");
    }

    #[test]
    fn nested_entries_get_headings_on_their_level_with_their_own_headings_below() {
        let f = fixture();
        let entries = [
            BundleEntry {
                level: 1,
                title: "Root",
                markdown: "# Root\n\n## Part\n",
            },
            BundleEntry {
                level: 2,
                title: "Child",
                markdown: "# Child\n\n## Part\n",
            },
            BundleEntry {
                level: 3,
                title: "Grandchild",
                markdown: "text\n",
            },
        ];
        let out = export_bundle(&f, "tree", &entries, PageBreakStyle::default(), None, None)
            .expect("bundle");
        let typ = std::fs::read_to_string(&out.typ_path).unwrap();
        let body = typ.split(")\n\n").nth(1).expect("body after preamble");
        let lines: Vec<&str> = body
            .lines()
            .filter(|l| l.contains("eading") || l.starts_with('='))
            .collect();
        assert_eq!(
            lines,
            [
                "#heading(level: 1)[#\"Root\"] <m2t-doc-section>",
                "== Part",
                "#heading(level: 2)[#\"Child\"] <m2t-doc-section>",
                "=== Part",
                "#heading(level: 3)[#\"Grandchild\"] <m2t-doc-section>",
            ],
            "{typ}"
        );
    }

    fn layout_entries() -> [BundleEntry<'static>; 2] {
        [
            BundleEntry {
                level: 1,
                title: "Alpha",
                markdown: "a body",
            },
            BundleEntry {
                level: 1,
                title: "Beta",
                markdown: "b body",
            },
        ]
    }

    fn export_layout(style: PageBreakStyle, header: Option<HeaderOptions>) -> String {
        let f = fixture();
        let out =
            export_bundle(&f, "layout", &layout_entries(), style, header, None).expect("bundle");
        std::fs::read_to_string(&out.typ_path).unwrap()
    }

    #[test]
    fn bundle_page_break_style_selects_how_documents_are_separated() {
        let brk = export_layout(PageBreakStyle::Break, None);
        assert_eq!(brk.matches("#pagebreak(weak: true)").count(), 2, "{brk}");
        assert_eq!(brk.matches("#page(").count(), 0, "{brk}");

        let section = export_layout(PageBreakStyle::Section, None);
        assert_eq!(
            section.matches("#pagebreak(weak: true)").count(),
            2,
            "{section}"
        );
        assert_eq!(
            section.matches("#page(header: none").count(),
            2,
            "{section}"
        );

        let none = export_layout(PageBreakStyle::Continuous, None);
        assert!(!none.contains("#pagebreak"), "{none}");
        assert!(none.contains("#heading(level: 1)[#\"Alpha\"]"), "{none}");
        assert!(none.contains("#heading(level: 1)[#\"Beta\"]"), "{none}");
    }

    #[test]
    fn bundle_header_option_adds_the_running_page_rule_before_the_body() {
        let typ = export_layout(PageBreakStyle::Break, Some(HeaderOptions::default()));
        let rule = typ.find("#set page(").expect("page rule");
        let first = typ.find("#heading(level: 1)").expect("first heading");
        assert!(rule < first, "{typ}");
        assert_eq!(typ.matches("#set page(").count(), 1, "{typ}");
        assert!(typ.contains("\"Release Pack\""), "{typ}");
    }

    #[test]
    fn bundle_without_header_option_leaves_the_templates_header_alone() {
        let typ = export_layout(PageBreakStyle::Break, None);
        assert!(!typ.contains("#set page("), "{typ}");
    }

    #[test]
    fn bundle_header_uses_the_cover_date_when_there_is_one() {
        let f = fixture();
        let entries = [BundleEntry {
            level: 1,
            title: "A",
            markdown: "x",
        }];
        let mut config = bundle_config(&f);
        config.meta.date = Some("2026-01-02".into());
        let out = Pipeline::new(config)
            .export_bundle_with(
                &entries,
                "dated",
                PageBreakStyle::default(),
                Some(HeaderOptions::default()),
                &f.typst(),
                None,
            )
            .unwrap();
        let typ = std::fs::read_to_string(&out.typ_path).unwrap();
        assert!(typ.contains("[#\"2026-01-02\"]"), "{typ}");
    }

    #[test]
    fn a_single_document_export_never_gets_the_running_page_rule() {
        let f = fixture();
        let out = export(&f, "single", "# T\n\nbody\n", &f.typst(), None).unwrap();
        let typ = std::fs::read_to_string(&out.typ_path).unwrap();
        assert!(!typ.contains("#set page("), "{typ}");
        assert!(!typ.contains("#pagebreak"), "{typ}");
    }

    #[test]
    fn bundle_replaces_a_caller_supplied_document_list() {
        let f = fixture();
        let entries = [BundleEntry {
            level: 1,
            title: "Only",
            markdown: "x\n",
        }];
        let mut config = bundle_config(&f);
        config.meta.documents = vec!["Stale".into()];
        let out = Pipeline::new(config)
            .export_bundle_with(
                &entries,
                "b",
                PageBreakStyle::default(),
                None,
                &f.typst(),
                None,
            )
            .unwrap();
        let typ = std::fs::read_to_string(out.typ_path).unwrap();
        assert!(typ.contains("documents: (\"Only\", )"), "{typ}");
        assert!(!typ.contains("Stale"), "{typ}");
    }

    #[test]
    fn bundle_with_an_outdated_template_warns_and_omits_the_list() {
        let f = fixture();
        let old = f.root.join("old.typ");
        std::fs::write(&old, "#let conf(title: none, doc) = doc\n").unwrap();
        let entries = [BundleEntry {
            level: 1,
            title: "A",
            markdown: "x\n",
        }];
        let spec = old.display().to_string();
        let mut config = bundle_config(&f);
        config.template = Some(&spec);
        let out = Pipeline::new(config)
            .export_bundle_with(
                &entries,
                "b",
                PageBreakStyle::default(),
                None,
                &f.typst(),
                None,
            )
            .unwrap();
        let codes: Vec<_> = out.warnings.iter().map(|w| w.code).collect();
        assert_eq!(
            codes,
            [
                PdfWarningCode::TemplateOutdated,
                PdfWarningCode::TemplateNoRest
            ]
        );
        let typ = std::fs::read_to_string(out.typ_path).unwrap();
        assert!(!typ.contains("documents:"), "{typ}");
    }

    fn export_with_template_source(
        f: &Fixture,
        conf_source: &str,
        meta: CoverMeta,
    ) -> (ExportOutcome, String) {
        let custom = f.root.join("custom.typ");
        std::fs::write(&custom, conf_source).unwrap();
        let spec = custom.display().to_string();
        let mut config = f.config();
        config.template = Some(&spec);
        config.meta = meta;
        let out = Pipeline::new(config)
            .export_pdf_with("x\n", "d", &f.typst(), None)
            .unwrap();
        let typ = std::fs::read_to_string(&out.typ_path).unwrap();
        (out, typ)
    }

    #[test]
    fn a_template_without_a_rest_sink_gets_one_no_rest_warning_and_only_declared_keys() {
        let f = fixture();
        let meta = CoverMeta {
            title: "T".into(),
            features: Some(vec!["F".into()]),
            logo: Some("l.png".into()),
            ..CoverMeta::default()
        };
        let (out, typ) = export_with_template_source(
            &f,
            "#let conf(title: none, features: none, doc) = doc\n",
            meta,
        );
        let no_rest: Vec<_> = out
            .warnings
            .iter()
            .filter(|w| w.code == PdfWarningCode::TemplateNoRest)
            .collect();
        assert_eq!(no_rest.len(), 1);
        assert!(no_rest[0].message.contains("..rest"), "{:?}", no_rest[0]);
        assert!(typ.contains("features: (\"F\", ),"), "{typ}");
        assert!(!typ.contains("logo:"), "{typ}");
        assert!(!typ.contains("approvers:"), "{typ}");
    }

    #[test]
    fn a_template_with_a_rest_sink_gets_every_key_and_no_no_rest_warning() {
        let f = fixture();
        let meta = CoverMeta {
            title: "T".into(),
            logo: Some("l.png".into()),
            ..CoverMeta::default()
        };
        let (out, typ) =
            export_with_template_source(&f, "#let conf(title: none, ..rest, doc) = doc\n", meta);
        assert!(
            out.warnings
                .iter()
                .all(|w| w.code != PdfWarningCode::TemplateNoRest),
            "{:?}",
            out.warnings
        );
        assert!(typ.contains("logo: \"l.png\","), "{typ}");
        assert!(typ.contains("approvers: none,"), "{typ}");
    }

    #[test]
    fn the_builtin_templates_never_warn_about_a_missing_rest_sink() {
        let f = fixture();
        let out = export(&f, "doc", "x\n", &f.typst(), None).unwrap();
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    }

    #[test]
    fn outdated_template_warning_names_the_template_dir_not_a_handoff_path() {
        let f = fixture();
        let old = f.root.join("old.typ");
        std::fs::write(&old, "#let conf(title: none, doc) = doc\n").unwrap();
        let spec = old.display().to_string();
        let mut config = f.config();
        config.template = Some(&spec);
        config.meta.doc_id = Some("D-1".into());
        let out = Pipeline::new(config)
            .export_pdf_with("x\n", "d", &f.typst(), None)
            .unwrap();
        let warning = &out.warnings[0];
        assert_eq!(warning.code, PdfWarningCode::TemplateOutdated);
        assert!(warning.message.contains(&f.templates.display().to_string()));
        assert!(!warning.message.contains(".handoff"), "{}", warning.message);
    }

    #[test]
    fn bundle_merges_warnings_and_cleans_every_documents_mermaid_svg() {
        let f = fixture();
        let seen = f.bin.join("seen.log");
        let body = format!(
            "ls '{}' > '{}'; {}",
            f.mermaid_cache().display(),
            seen.display(),
            f.logging_compile()
        );
        let typst = fake_typst(&f.bin, "Noto Sans CJK JP", &body);
        let mmdc = fake_mmdc(&f.bin, true);
        let diagram = "```mermaid\nflowchart TD\n A-->B\n```\n";
        let first = format!("{diagram}\n![x](missing.png)\n");
        let entries = [
            BundleEntry {
                level: 1,
                title: "One",
                markdown: &first,
            },
            BundleEntry {
                level: 1,
                title: "Two",
                markdown: diagram,
            },
        ];
        let out = Pipeline::new(bundle_config(&f))
            .export_bundle_with(
                &entries,
                "b",
                PageBreakStyle::default(),
                None,
                &typst,
                Some(&mmdc),
            )
            .unwrap();
        let codes: Vec<_> = out.warnings.iter().map(|w| w.code).collect();
        assert_eq!(codes, [PdfWarningCode::ImageNotFound]);
        let during = std::fs::read_to_string(&seen).unwrap();
        assert_eq!(during.matches(".svg").count(), 2, "{during:?}");
        assert!(!f.mermaid_cache().exists());
    }

    #[test]
    fn bundle_rejects_a_slug_that_could_escape_the_output_dir() {
        let f = fixture();
        let entries = [BundleEntry {
            level: 1,
            title: "A",
            markdown: "x",
        }];
        let err =
            export_bundle(&f, "../x", &entries, PageBreakStyle::default(), None, None).unwrap_err();
        assert!(err.to_string().contains("Invalid document slug"), "{err}");
    }

    #[test]
    fn quote_stderr_truncates_long_output() {
        let long = "e".repeat(STDERR_MAX_CHARS + 50);
        let quoted = quote_stderr(&long);
        assert!(quoted.ends_with("..."));
        assert_eq!(quote_stderr("  \n"), "");
    }
}
