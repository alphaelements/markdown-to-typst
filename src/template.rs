//! Typst template management for PDF export.
//!
//! # Where templates live
//!
//! A *template directory* (chosen by the caller, for example
//! `<project>/templates/`) holds one `.typ` file per template. Three are built
//! into the crate:
//!
//! | File         | Purpose                                              |
//! |--------------|------------------------------------------------------|
//! | `default.typ`| General purpose: cover, table of contents, running header, page numbers |
//! | `report.typ` | Reports: serif body, organization on the cover, a new page per chapter |
//! | `spec.typ`   | Specifications: document-info table on the cover, deeper numbering, shaded table headers |
//!
//! The first export creates whichever of these is missing
//! ([`ensure_templates`]). A file that already exists is **never**
//! overwritten, so edits made by a user or an AI survive every later export.
//! Deleting a file restores the built-in version on the next export.
//!
//! # How a template is applied
//!
//! The intermediate `.typ` file starts with the preamble produced by
//! [`render_preamble`]:
//!
//! ```typst
//! #import "/templates/default.typ": conf
//! #show: conf.with(title: "...", author: "...", font-sans: ("Noto Sans CJK JP",))
//! ```
//!
//! so page layout is owned by the template (`conf` plus the cover / toc /
//! header / footer functions it calls) and the converted Markdown is only the
//! body. The path is root-absolute, so `typst compile` must be run with
//! `--root` set to a directory that contains the template
//! ([`typst_import_path`]).
//!
//! # Custom templates
//!
//! A custom template is any `.typ` file that exports a `conf` function with
//! the same signature as `default.typ`. Name one that lives in the template
//! directory by its stem (`report`), or point at any other file by path
//! ([`prepare_template`]).
//!
//! # Fonts
//!
//! [`detect_fonts`] asks Typst which families it can actually see (the
//! `typst fonts` CLI command, or the compiler's own font search in a
//! `bundled-typst` build) and [`select_fonts`] picks the Japanese-capable ones
//! in preference order (Noto CJK JP, IPA, then macOS / Windows system fonts).
//! They are passed to the template as `font-sans` / `font-serif`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
#[cfg(not(feature = "bundled-typst"))]
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{bail, Context, Result};

use crate::types::FontData;

/// File extension of Typst sources.
const TYPST_EXT: &str = "typ";

/// Distinguishes the temp files of concurrent [`atomic_write`] calls within one
/// process.
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Writes `content` to `path` through a sibling temp file and a rename, so a
/// reader never sees a half-written template.
pub(crate) fn atomic_write(path: &Path, content: &[u8]) -> Result<()> {
    use std::io::Write;

    let dir = path
        .parent()
        .with_context(|| format!("Cannot determine parent directory for {}", path.display()))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .with_context(|| format!("Invalid file name for {}", path.display()))?;
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = dir.join(format!(".{file_name}.tmp.{}.{seq}", std::process::id()));

    let write_tmp = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp_path)?;
        f.write_all(content)?;
        f.sync_all()
    };
    if let Err(e) = write_tmp() {
        // Best effort: the write error is the one worth reporting; a leftover
        // temp file only costs disk space.
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e).with_context(|| format!("Failed to write temp file {}", tmp_path.display()));
    }
    if let Err(e) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e).with_context(|| format!("Failed to move template into {}", path.display()));
    }
    Ok(())
}

/// Expands a leading `~/` (or `~\`) against the user's home directory; any
/// other path, or one with no resolvable home directory, is returned unchanged
/// (a still-tilde'd path then fails the later "file not found" check).
fn expand_tilde(path: &str) -> String {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .filter(|h| !h.is_empty());
    expand_tilde_with(path, home)
}

fn expand_tilde_with(path: &str, home: Option<String>) -> String {
    let rest = path.strip_prefix("~/").or_else(|| path.strip_prefix(r"~\"));
    match (rest, home) {
        (Some(rest), Some(home)) => Path::new(&home).join(rest).to_string_lossy().into_owned(),
        _ => path.to_string(),
    }
}

/// A template shipped inside the binary.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::template::BuiltinTemplate;
///
/// assert_eq!(BuiltinTemplate::Report.name(), "report");
/// assert_eq!(BuiltinTemplate::Report.file_name(), "report.typ");
/// assert!(BuiltinTemplate::Default.source().contains("#let conf"));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinTemplate {
    /// General purpose: cover, table of contents, running header, page numbers.
    Default,
    /// Reports: serif body, organization on the cover, a new page per chapter.
    Report,
    /// Specifications: document-info table on the cover, deeper numbering.
    Spec,
}

impl BuiltinTemplate {
    /// Every built-in template, in creation order.
    pub const ALL: [BuiltinTemplate; 3] = [
        BuiltinTemplate::Default,
        BuiltinTemplate::Report,
        BuiltinTemplate::Spec,
    ];

    /// File stem, which is also the name callers pass to select it.
    pub fn name(self) -> &'static str {
        match self {
            BuiltinTemplate::Default => "default",
            BuiltinTemplate::Report => "report",
            BuiltinTemplate::Spec => "spec",
        }
    }

    /// File name inside the template directory (`<name>.typ`).
    pub fn file_name(self) -> &'static str {
        match self {
            BuiltinTemplate::Default => "default.typ",
            BuiltinTemplate::Report => "report.typ",
            BuiltinTemplate::Spec => "spec.typ",
        }
    }

    /// The embedded source text.
    pub fn source(self) -> &'static str {
        match self {
            BuiltinTemplate::Default => include_str!("templates/default.typ"),
            BuiltinTemplate::Report => include_str!("templates/report.typ"),
            BuiltinTemplate::Spec => include_str!("templates/spec.typ"),
        }
    }
}

/// Create `template_dir` and any built-in template missing from it. Existing
/// files are left byte-for-byte untouched. Returns the files that were created,
/// in [`BuiltinTemplate::ALL`] order; an empty list means nothing needed
/// creating.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::template::ensure_templates;
///
/// let dir = tempfile::tempdir()?;
/// let created = ensure_templates(dir.path())?;
/// assert_eq!(created.len(), 3);
/// // A second call creates nothing and leaves edits alone.
/// assert!(ensure_templates(dir.path())?.is_empty());
/// # Ok::<(), anyhow::Error>(())
/// ```
pub fn ensure_templates(template_dir: &Path) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(template_dir)
        .with_context(|| format!("Failed to create templates dir: {}", template_dir.display()))?;
    let mut created = Vec::new();
    for template in BuiltinTemplate::ALL {
        let path = template_dir.join(template.file_name());
        if path.exists() {
            continue;
        }
        atomic_write(&path, template.source().as_bytes())
            .with_context(|| format!("Failed to write template: {}", path.display()))?;
        created.push(path);
    }
    Ok(created)
}

/// A template chosen for an export.
///
/// # Examples
///
/// ```
/// use std::path::Path;
/// use markdown_to_typst::template::prepare_template;
///
/// let dir = tempfile::tempdir()?;
/// let resolved = prepare_template(dir.path(), dir.path(), Some("report"))?;
/// assert!(resolved.in_templates_dir);
/// assert!(resolved.path.ends_with("report.typ"));
/// # let _: &Path = &resolved.path;
/// # Ok::<(), anyhow::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTemplate {
    /// Absolute-or-as-given path of the `.typ` file to import.
    pub path: PathBuf,
    /// `true` when the file lives in the template directory (selected by name
    /// or defaulted); `false` for a file selected by path.
    pub in_templates_dir: bool,
}

/// Make sure the built-in templates exist in `template_dir`, then resolve
/// `spec` to a file.
///
/// `spec` is one of:
/// - `None` - `default.typ`;
/// - a bare name, with or without `.typ` (`report`, `spec.typ`) - a file in
///   `template_dir`;
/// - anything else - a path, absolute or relative to `project_dir`.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::template::prepare_template;
///
/// let dir = tempfile::tempdir()?;
/// let resolved = prepare_template(dir.path(), dir.path(), None)?;
/// assert!(resolved.path.ends_with("default.typ"));
/// // An unknown name is an error that lists the available templates.
/// assert!(prepare_template(dir.path(), dir.path(), Some("nope")).is_err());
/// # Ok::<(), anyhow::Error>(())
/// ```
pub fn prepare_template(
    template_dir: &Path,
    project_dir: &Path,
    spec: Option<&str>,
) -> Result<ResolvedTemplate> {
    ensure_templates(template_dir)?;
    resolve_template(template_dir, project_dir, spec)
}

fn resolve_template(
    template_dir: &Path,
    project_dir: &Path,
    spec: Option<&str>,
) -> Result<ResolvedTemplate> {
    let spec = spec.map(str::trim).filter(|s| !s.is_empty());
    let dir = template_dir;
    let Some(spec) = spec else {
        return Ok(ResolvedTemplate {
            path: dir.join(BuiltinTemplate::Default.file_name()),
            in_templates_dir: true,
        });
    };

    if is_bare_template_name(spec) {
        let file_name = if spec.ends_with(".typ") {
            spec.to_string()
        } else {
            format!("{spec}.{TYPST_EXT}")
        };
        let path = dir.join(&file_name);
        if !path.is_file() {
            bail!(
                "Template '{spec}' not found in {}. Available templates: {}. \
                 Pass a path to use a template stored elsewhere.",
                dir.display(),
                list_templates(dir).join(", ")
            );
        }
        return Ok(ResolvedTemplate {
            path,
            in_templates_dir: true,
        });
    }

    let expanded = expand_tilde(spec);
    let candidate = Path::new(&expanded);
    let path = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        project_dir.join(candidate)
    };
    if path.extension().and_then(|e| e.to_str()) != Some(TYPST_EXT) {
        bail!(
            "Template path '{}' must be a .{TYPST_EXT} file",
            path.display()
        );
    }
    if !path.is_file() {
        bail!("Template file not found: {}", path.display());
    }
    Ok(ResolvedTemplate {
        path,
        in_templates_dir: false,
    })
}

/// `report` and `spec.typ` are names; `docs/x.typ`, `/abs/x.typ` and `..\x.typ`
/// are paths.
fn is_bare_template_name(spec: &str) -> bool {
    !spec.is_empty()
        && !spec.contains(['/', '\\', '~'])
        && spec != "."
        && spec != ".."
        && !spec.starts_with('.')
}

fn list_templates(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| {
                    let p = e.path();
                    (p.extension().and_then(|x| x.to_str()) == Some(TYPST_EXT))
                        .then(|| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                        .flatten()
                })
                .collect()
        })
        // An unreadable directory only costs the "available templates" hint
        // in an error message that is already being produced.
        .unwrap_or_default();
    names.sort();
    names
}

/// Root-absolute Typst import path for `template` (`/templates/x.typ`),
/// valid when `typst compile --root <root>` is used. Fails when the template is
/// outside `root`, because Typst refuses to read files outside its root.
///
/// # Examples
///
/// ```
/// use std::path::Path;
/// use markdown_to_typst::template::typst_import_path;
///
/// let path = typst_import_path(Path::new("/p"), Path::new("/p/templates/x.typ"))?;
/// assert_eq!(path, "/templates/x.typ");
/// assert!(typst_import_path(Path::new("/p"), Path::new("/elsewhere/x.typ")).is_err());
/// # Ok::<(), anyhow::Error>(())
/// ```
pub fn typst_import_path(root: &Path, template: &Path) -> Result<String> {
    let rel = template.strip_prefix(root).with_context(|| {
        format!(
            "Template {} is outside the Typst root {}; move it inside the project or choose another template",
            template.display(),
            root.display()
        )
    })?;
    let mut out = String::new();
    for component in rel.components() {
        match component {
            std::path::Component::Normal(part) => {
                out.push('/');
                out.push_str(&part.to_string_lossy());
            }
            other => bail!(
                "Template path {} contains an unsupported component {other:?}",
                template.display()
            ),
        }
    }
    Ok(out)
}

// --- Fonts ------------------------------------------------------

/// Japanese-capable sans families, most preferred first.
const SANS_CANDIDATES: &[&str] = &[
    "Noto Sans CJK JP",
    "Noto Sans JP",
    "IPAexGothic",
    "IPAGothic",
    "IPAPGothic",
    "Hiragino Sans",
    "Hiragino Kaku Gothic ProN",
    "Yu Gothic",
    "Meiryo",
    "BIZ UDPGothic",
];

/// Japanese-capable serif families, most preferred first.
const SERIF_CANDIDATES: &[&str] = &[
    "Noto Serif CJK JP",
    "Noto Serif JP",
    "IPAexMincho",
    "IPAMincho",
    "IPAPMincho",
    "Hiragino Mincho ProN",
    "Yu Mincho",
    "BIZ UDPMincho",
];

/// Japanese font families found on the system, in preference order. Either
/// list can be empty.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::template::select_fonts;
///
/// let fonts = select_fonts(&["Noto Sans CJK JP", "DejaVu Sans"]);
/// assert_eq!(fonts.sans, ["Noto Sans CJK JP"]);
/// assert!(fonts.serif.is_empty());
/// assert!(!fonts.is_empty());
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontSelection {
    /// Sans-serif families, in preference order.
    pub sans: Vec<String>,
    /// Serif families, in preference order.
    pub serif: Vec<String>,
}

/// Families a caller chose for a document, taking the place of the detected
/// ones. A `None` field keeps the detected families.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::template::{FontOverride, FontSelection};
///
/// let fonts = FontSelection::default().with_override(&FontOverride {
///     sans: Some("Arial".into()),
///     serif: None,
/// });
/// assert_eq!(fonts.sans, ["Arial"]);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontOverride {
    /// Sans-serif family replacing the detected list.
    pub sans: Option<String>,
    /// Serif family replacing the detected list.
    pub serif: Option<String>,
}

impl FontSelection {
    /// This selection with the families named in `choice` in place of the
    /// detected ones.
    #[must_use]
    pub fn with_override(mut self, choice: &FontOverride) -> Self {
        if let Some(sans) = &choice.sans {
            self.sans = vec![sans.clone()];
        }
        if let Some(serif) = &choice.serif {
            self.serif = vec![serif.clone()];
        }
        self
    }

    /// `true` when no Japanese font was found at all.
    pub fn is_empty(&self) -> bool {
        self.sans.is_empty() && self.serif.is_empty()
    }

    /// Message for the export response when no Japanese font was found:
    /// Japanese text would render as missing-glyph boxes.
    ///
    /// # Examples
    ///
    /// ```
    /// use markdown_to_typst::template::FontSelection;
    ///
    /// assert!(FontSelection::default().missing_warning().is_some());
    /// ```
    pub fn missing_warning(&self) -> Option<String> {
        self.is_empty().then(|| {
            "No Japanese font was found by Typst; Japanese text will render as blank boxes. \
             Install Noto Sans CJK JP (e.g. `apt install fonts-noto-cjk`, `brew install --cask font-noto-sans-cjk-jp`) \
             or IPA fonts (`apt install fonts-ipafont`), or set TYPST_FONT_PATHS to a directory containing one."
                .to_string()
        })
    }
}

/// Pick the Japanese-capable families out of `available` (family names as
/// printed by `typst fonts`). Matching is case-insensitive; the result uses
/// the candidate's canonical spelling and preference order.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::template::select_fonts;
///
/// let fonts = select_fonts(&["noto serif cjk jp"]);
/// assert_eq!(fonts.serif, ["Noto Serif CJK JP"]);
/// ```
pub fn select_fonts<S: AsRef<str>>(available: &[S]) -> FontSelection {
    let pick = |candidates: &[&str]| -> Vec<String> {
        candidates
            .iter()
            .filter(|c| available.iter().any(|a| a.as_ref().eq_ignore_ascii_case(c)))
            .map(|c| (*c).to_string())
            .collect()
    };
    FontSelection {
        sans: pick(SANS_CANDIDATES),
        serif: pick(SERIF_CANDIDATES),
    }
}

/// Parse `typst fonts` output: one family name per line.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::template::parse_typst_fonts;
///
/// assert_eq!(parse_typst_fonts("Arial\n\n  Noto Sans CJK JP \n"), ["Arial", "Noto Sans CJK JP"]);
/// ```
pub fn parse_typst_fonts(output: &str) -> Vec<String> {
    output
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// Ask the Typst binary which font families it can see and select the
/// Japanese ones. Honors `TYPST_FONT_PATHS` because Typst itself does.
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use markdown_to_typst::template::detect_fonts;
///
/// let fonts = detect_fonts(Path::new("typst"))?;
/// println!("{:?}", fonts.sans);
/// # Ok::<(), anyhow::Error>(())
/// ```
#[cfg(not(feature = "bundled-typst"))]
pub fn detect_fonts(typst: &Path) -> Result<FontSelection> {
    Ok(select_fonts(&typst_font_families(typst)?))
}

#[cfg(not(feature = "bundled-typst"))]
fn typst_font_families(typst: &Path) -> Result<Vec<String>> {
    let output = Command::new(typst)
        .arg("fonts")
        .output()
        .with_context(|| format!("Failed to run `{} fonts`", typst.display()))?;
    if !output.status.success() {
        bail!(
            "`{} fonts` failed ({}): {}",
            typst.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(parse_typst_fonts(&String::from_utf8_lossy(&output.stdout)))
}

/// Ask the built-in compiler which font families it can see (system fonts,
/// `TYPST_FONT_PATHS`, embedded Latin fonts) and select the Japanese ones.
/// `typst` is ignored: there is no executable to run in a `bundled-typst`
/// build; the parameter keeps the signature of the CLI build.
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use markdown_to_typst::template::detect_fonts;
///
/// let fonts = detect_fonts(Path::new("typst"))?;
/// println!("{:?}", fonts.sans);
/// # Ok::<(), anyhow::Error>(())
/// ```
#[cfg(feature = "bundled-typst")]
pub fn detect_fonts(_typst: &Path) -> Result<FontSelection> {
    Ok(select_fonts(&crate::bundled::font_families()?))
}

/// [`detect_fonts`] that also counts the fonts the caller supplies in `extra`
/// (a `bundled-typst` build adds them to the fonts the compiler sees; the
/// Typst CLI cannot load in-memory fonts, so there `extra` is ignored).
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use markdown_to_typst::template::detect_fonts_with_extra;
///
/// let fonts = detect_fonts_with_extra(Path::new("typst"), &[])?;
/// println!("{:?}", fonts.sans);
/// # Ok::<(), anyhow::Error>(())
/// ```
#[cfg(not(feature = "bundled-typst"))]
pub fn detect_fonts_with_extra(typst: &Path, _extra: &[FontData]) -> Result<FontSelection> {
    detect_fonts(typst)
}

/// Every font family Typst can see, plus those of the fonts in `extra` (a
/// `bundled-typst` build; the Typst CLI cannot load in-memory fonts, so
/// there `extra` is ignored).
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use markdown_to_typst::template::detect_font_families_with_extra;
///
/// let families = detect_font_families_with_extra(Path::new("typst"), &[])?;
/// println!("{}", families.len());
/// # Ok::<(), anyhow::Error>(())
/// ```
#[cfg(not(feature = "bundled-typst"))]
pub fn detect_font_families_with_extra(typst: &Path, _extra: &[FontData]) -> Result<Vec<String>> {
    typst_font_families(typst)
}

/// Every font family the built-in compiler can see, plus those of the fonts
/// in `extra`. `typst` is ignored, as in [`detect_fonts`].
///
/// # Errors
///
/// An `extra` entry that is not a font file.
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use markdown_to_typst::template::detect_font_families_with_extra;
///
/// let families = detect_font_families_with_extra(Path::new("typst"), &[])?;
/// println!("{}", families.len());
/// # Ok::<(), anyhow::Error>(())
/// ```
#[cfg(feature = "bundled-typst")]
pub fn detect_font_families_with_extra(_typst: &Path, extra: &[FontData]) -> Result<Vec<String>> {
    crate::bundled::font_families_with_extra(extra)
}

/// [`detect_fonts`] that also counts the fonts the caller supplies in `extra`.
/// `typst` is ignored, as in [`detect_fonts`].
///
/// # Errors
///
/// An `extra` entry that is not a font file.
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use markdown_to_typst::template::detect_fonts_with_extra;
///
/// let fonts = detect_fonts_with_extra(Path::new("typst"), &[])?;
/// println!("{:?}", fonts.sans);
/// # Ok::<(), anyhow::Error>(())
/// ```
#[cfg(feature = "bundled-typst")]
pub fn detect_fonts_with_extra(_typst: &Path, extra: &[FontData]) -> Result<FontSelection> {
    Ok(select_fonts(&crate::bundled::font_families_with_extra(
        extra,
    )?))
}

// --- Preamble ----------------------------------------------

/// Cover-page metadata handed to the template's `conf` function.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::template::CoverMeta;
///
/// let meta = CoverMeta {
///     title: "Design".into(),
///     author: Some("A. Author".into()),
///     version: Some("1.0".into()),
///     ..CoverMeta::default()
/// };
/// assert_eq!(meta.title, "Design");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoverMeta {
    /// Document title shown on the cover.
    pub title: String,
    /// Subtitle shown under the title.
    pub subtitle: Option<String>,
    /// Author shown on the cover.
    pub author: Option<String>,
    /// Display date; the template falls back to today when `None`.
    pub date: Option<String>,
    /// `Some(b)` forces the template's `show-toc` switch; `None` leaves the
    /// template's own default.
    pub show_toc: Option<bool>,
    /// Document identifier shown on the cover (`doc-id` in `conf`).
    pub doc_id: Option<String>,
    /// Document version shown on the cover (`version` in `conf`).
    pub version: Option<String>,
    /// Lifecycle status shown on the cover (`status` in `conf`).
    pub status: Option<String>,
    /// Issuing organization shown on the cover (`organization` in `conf`).
    pub organization: Option<String>,
    /// Titles of the documents merged into a bundle PDF, in order; shown on
    /// the cover (`documents` in `conf`). Empty for a single-document export.
    pub documents: Vec<String>,
}

impl CoverMeta {
    /// Drops the extended cover fields (`doc-id`, `version`, `status`,
    /// `organization`) that `template_source`'s `conf` signature does not
    /// declare. Templates are never overwritten once generated, so a project
    /// may still carry a `default.typ` from before these parameters existed;
    /// passing them to it would fail the Typst compile with "unexpected
    /// argument".
    ///
    /// # Examples
    ///
    /// ```
    /// use markdown_to_typst::template::CoverMeta;
    ///
    /// let meta = CoverMeta { doc_id: Some("D-1".into()), ..CoverMeta::default() };
    /// // A template whose `conf` does not declare `doc-id` cannot receive it.
    /// let meta = meta.restrict_to_template("#let conf(title: none, body) = body");
    /// assert_eq!(meta.doc_id, None);
    /// ```
    pub fn restrict_to_template(mut self, template_source: &str) -> Self {
        let declares = |param: &str| declares_param(template_source, param);
        if !declares("doc-id") {
            self.doc_id = None;
        }
        if !declares("version") {
            self.version = None;
        }
        if !declares("status") {
            self.status = None;
        }
        if !declares("organization") {
            self.organization = None;
        }
        if !declares("documents") {
            self.documents.clear();
        }
        self
    }
}

/// `true` when `source` contains `<param>:` as a whole parameter name (not the
/// tail of a longer one such as `show-status:`).
fn declares_param(source: &str, param: &str) -> bool {
    let needle = format!("{param}:");
    source.match_indices(&needle).any(|(at, _)| {
        source[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '-' || c == '_'))
    })
}

/// Quote `s` as a Typst string literal.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::template::typst_string;
///
/// assert_eq!(typst_string(r#"say "hi""#), r#""say \"hi\"""#);
/// assert_eq!(typst_string("a\nb"), "\"a\\nb\"");
/// ```
pub fn typst_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn typst_array(items: &[String]) -> String {
    let mut out = String::from("(");
    for item in items {
        out.push_str(&typst_string(item));
        out.push_str(", ");
    }
    out.push(')');
    out
}

/// The `#import` + `#show: conf.with(...)` header that applies `import_path`
/// (from [`typst_import_path`]) to the body that follows. Fonts the system
/// lacks are omitted so the template's own defaults stay in force.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::template::{render_preamble, CoverMeta, FontSelection};
///
/// let meta = CoverMeta { title: "Doc".into(), ..CoverMeta::default() };
/// let preamble = render_preamble("/templates/default.typ", &meta, &FontSelection::default());
/// assert!(preamble.starts_with("#import \"/templates/default.typ\": conf"));
/// assert!(preamble.contains("title: \"Doc\""));
/// ```
pub fn render_preamble(import_path: &str, meta: &CoverMeta, fonts: &FontSelection) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "#import {}: conf", typst_string(import_path));
    out.push_str("#show: conf.with(\n");
    let _ = writeln!(out, "  title: {},", typst_string(&meta.title));
    for (key, value) in [
        ("subtitle", &meta.subtitle),
        ("author", &meta.author),
        ("date", &meta.date),
        ("doc-id", &meta.doc_id),
        ("version", &meta.version),
        ("status", &meta.status),
        ("organization", &meta.organization),
    ] {
        if let Some(v) = value {
            let _ = writeln!(out, "  {key}: {},", typst_string(v));
        }
    }
    if let Some(show_toc) = meta.show_toc {
        let _ = writeln!(out, "  show-toc: {show_toc},");
    }
    if !meta.documents.is_empty() {
        let _ = writeln!(out, "  documents: {},", typst_array(&meta.documents));
    }
    if !fonts.sans.is_empty() {
        let _ = writeln!(out, "  font-sans: {},", typst_array(&fonts.sans));
    }
    if !fonts.serif.is_empty() {
        let _ = writeln!(out, "  font-serif: {},", typst_array(&fonts.serif));
    }
    out.push_str(")\n\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(all(unix, not(feature = "bundled-typst")))]
    use crate::test_support::write_executable_script;
    use std::fs;

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    // --- ensure_templates ---

    #[test]
    fn ensure_creates_all_three_templates_when_dir_is_absent() {
        let h = dir();
        let created = ensure_templates(h.path()).unwrap();
        assert_eq!(created.len(), 3);
        for t in BuiltinTemplate::ALL {
            let p = h.path().join(t.file_name());
            assert_eq!(fs::read_to_string(&p).unwrap(), t.source(), "{p:?}");
        }
    }

    #[test]
    fn ensure_never_overwrites_a_user_edited_template() {
        let h = dir();
        ensure_templates(h.path()).unwrap();
        let edited = h.path().join("default.typ");
        fs::write(&edited, "// my custom layout\n").unwrap();

        let created = ensure_templates(h.path()).unwrap();

        assert!(created.is_empty(), "nothing is missing: {created:?}");
        assert_eq!(
            fs::read_to_string(&edited).unwrap(),
            "// my custom layout\n"
        );
    }

    #[test]
    fn ensure_recreates_only_the_deleted_template() {
        let h = dir();
        ensure_templates(h.path()).unwrap();
        fs::write(h.path().join("report.typ"), "// edited\n").unwrap();
        fs::remove_file(h.path().join("spec.typ")).unwrap();

        let created = ensure_templates(h.path()).unwrap();

        assert_eq!(created, vec![h.path().join("spec.typ")]);
        assert_eq!(
            fs::read_to_string(h.path().join("report.typ")).unwrap(),
            "// edited\n"
        );
    }

    #[test]
    fn ensure_keeps_unrelated_files_in_templates_dir() {
        let h = dir();
        fs::write(h.path().join("company.typ"), "// mine").unwrap();
        ensure_templates(h.path()).unwrap();
        assert_eq!(
            fs::read_to_string(h.path().join("company.typ")).unwrap(),
            "// mine"
        );
    }

    #[test]
    fn ensure_creates_a_missing_nested_template_dir_anywhere() {
        let h = dir();
        let nested = h.path().join("a/b/tpl");
        let created = ensure_templates(&nested).unwrap();
        assert_eq!(created.len(), 3);
        for t in BuiltinTemplate::ALL {
            assert!(nested.join(t.file_name()).is_file(), "{}", t.file_name());
        }
        // No stray temp files are left beside the templates.
        let leftovers: Vec<_> = fs::read_dir(&nested)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn ensure_does_not_touch_a_dot_handoff_directory() {
        // The crate is project-layout agnostic: only the directory it is given
        // is written.
        let h = dir();
        let tpl = h.path().join("custom-templates");
        ensure_templates(&tpl).unwrap();
        assert!(!h.path().join(".handoff").exists());
    }

    // --- embedded template contract ---

    #[test]
    fn every_builtin_template_exports_conf_with_the_shared_signature() {
        for t in BuiltinTemplate::ALL {
            let src = t.source();
            assert!(src.contains("#let conf("), "{}: no conf()", t.file_name());
            for param in [
                "title:",
                "subtitle:",
                "author:",
                "date:",
                "font-sans:",
                "font-serif:",
                "font-mono:",
                "show-cover:",
                "show-toc:",
                "doc-id:",
                "version:",
                "status:",
                "organization:",
                "documents:",
            ] {
                assert!(src.contains(param), "{} lacks {param}", t.file_name());
            }
        }
    }

    #[test]
    fn default_template_has_cover_toc_header_footer_and_page_numbers() {
        let src = BuiltinTemplate::Default.source();
        for needle in [
            "#let cover-page(",
            "outline(",
            "#let page-header(",
            "#let page-footer(",
            "counter(page)",
            "set heading(numbering",
            "datetime.today()",
        ] {
            assert!(src.contains(needle), "default.typ lacks {needle}");
        }
    }

    #[test]
    fn report_and_spec_import_shared_parts_from_default() {
        for t in [BuiltinTemplate::Report, BuiltinTemplate::Spec] {
            assert!(
                t.source().contains("#import \"default.typ\":"),
                "{}",
                t.file_name()
            );
        }
    }

    #[test]
    fn files_in_a_parts_subdirectory_are_not_selectable_templates() {
        let h = dir();
        fs::create_dir_all(h.path().join("parts")).unwrap();
        fs::write(h.path().join("parts/req-meta.typ"), "#let req-meta() = []").unwrap();
        ensure_templates(h.path()).unwrap();
        let err = prepare_template(h.path(), h.path(), Some("req-meta")).unwrap_err();
        let message = format!("{err:#}");
        assert!(message.contains("not found"), "{message}");
        assert!(!message.contains("parts"), "{message}");
        assert_eq!(list_templates(h.path()), vec!["default", "report", "spec"]);
    }

    #[test]
    fn builtin_names_are_stems_of_their_file_names() {
        for t in BuiltinTemplate::ALL {
            assert_eq!(format!("{}.typ", t.name()), t.file_name());
        }
    }

    // --- prepare_template / resolve ---

    #[test]
    fn prepare_without_spec_generates_and_returns_default() {
        let h = dir();
        let project = dir();
        let r = prepare_template(h.path(), project.path(), None).unwrap();
        assert_eq!(r.path, h.path().join("default.typ"));
        assert!(r.in_templates_dir);
        assert!(r.path.is_file(), "generated on first use");
    }

    #[test]
    fn prepare_blank_spec_is_default() {
        let h = dir();
        let r = prepare_template(h.path(), h.path(), Some("  ")).unwrap();
        assert_eq!(r.path, h.path().join("default.typ"));
    }

    #[test]
    fn prepare_selects_builtin_by_stem_or_file_name() {
        let h = dir();
        for spec in ["report", "report.typ"] {
            let r = prepare_template(h.path(), h.path(), Some(spec)).unwrap();
            assert_eq!(r.path, h.path().join("report.typ"), "{spec}");
            assert!(r.in_templates_dir);
        }
    }

    #[test]
    fn prepare_selects_a_user_template_added_to_the_templates_dir() {
        let h = dir();
        fs::create_dir_all(h.path()).unwrap();
        fs::write(h.path().join("company.typ"), "#let conf(doc) = doc").unwrap();
        let r = prepare_template(h.path(), h.path(), Some("company")).unwrap();
        assert_eq!(r.path, h.path().join("company.typ"));
    }

    #[test]
    fn prepare_unknown_name_lists_available_templates() {
        let h = dir();
        let err = prepare_template(h.path(), h.path(), Some("nope"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("'nope'"), "{err}");
        assert!(err.contains("default, report, spec"), "{err}");
    }

    #[test]
    fn prepare_accepts_a_custom_path_relative_to_project() {
        let h = dir();
        let project = dir();
        fs::create_dir_all(project.path().join("design")).unwrap();
        fs::write(
            project.path().join("design/mine.typ"),
            "#let conf(doc) = doc",
        )
        .unwrap();
        let r = prepare_template(h.path(), project.path(), Some("design/mine.typ")).unwrap();
        assert_eq!(r.path, project.path().join("design/mine.typ"));
        assert!(!r.in_templates_dir);
    }

    #[test]
    fn prepare_accepts_an_absolute_custom_path() {
        let h = dir();
        let elsewhere = dir();
        let file = elsewhere.path().join("abs.typ");
        fs::write(&file, "#let conf(doc) = doc").unwrap();
        let r = prepare_template(h.path(), h.path(), Some(file.to_str().unwrap())).unwrap();
        assert_eq!(r.path, file);
    }

    #[test]
    fn prepare_rejects_missing_custom_path() {
        let h = dir();
        let err = prepare_template(h.path(), h.path(), Some("design/none.typ"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("not found"), "{err}");
    }

    #[test]
    fn prepare_rejects_non_typ_custom_path() {
        let h = dir();
        fs::write(h.path().join("t.txt"), "x").unwrap();
        let err = prepare_template(h.path(), h.path(), Some("./t.txt"))
            .unwrap_err()
            .to_string();
        assert!(err.contains(".typ"), "{err}");
    }

    #[test]
    fn dot_prefixed_names_are_paths_not_template_names() {
        // `..` must never be read as a template name joined onto templates/.
        let h = dir();
        assert!(prepare_template(h.path(), h.path(), Some("..")).is_err());
        assert!(prepare_template(h.path(), h.path(), Some(".hidden")).is_err());
    }

    #[test]
    fn tilde_expands_against_the_given_home_only_with_a_separator() {
        let home = Some("/home/u".to_string());
        assert_eq!(
            Path::new(&expand_tilde_with("~/x/t.typ", home.clone())),
            Path::new("/home/u/x/t.typ")
        );
        assert_eq!(
            Path::new(&expand_tilde_with(r"~\x\t.typ", home.clone())),
            Path::new("/home/u").join(r"x\t.typ")
        );
        // `~user` and a bare `~` are not expanded.
        assert_eq!(expand_tilde_with("~u/t.typ", home.clone()), "~u/t.typ");
        assert_eq!(expand_tilde_with("~", home), "~");
        // Without a home directory the path is returned unchanged.
        assert_eq!(expand_tilde_with("~/t.typ", None), "~/t.typ");
    }

    // --- typst_import_path ---

    #[test]
    fn import_path_is_root_absolute_with_forward_slashes() {
        let root = Path::new("/proj");
        let t = Path::new("/proj/templates/default.typ");
        assert_eq!(
            typst_import_path(root, t).unwrap(),
            "/templates/default.typ"
        );
    }

    #[test]
    fn import_path_outside_root_is_an_error_naming_both() {
        let err = typst_import_path(Path::new("/proj"), Path::new("/elsewhere/t.typ"))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("/elsewhere/t.typ") && err.contains("/proj"),
            "{err}"
        );
    }

    #[test]
    fn import_path_rejects_parent_components() {
        let t = Path::new("/proj/../etc/t.typ");
        assert!(typst_import_path(Path::new("/proj"), t).is_err());
    }

    // --- fonts ---

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn select_fonts_prefers_noto_then_ipa_in_order() {
        let available = names(&[
            "IPAMincho",
            "DejaVu Sans Mono",
            "IPAexGothic",
            "Noto Sans CJK JP",
            "Noto Serif CJK JP",
            "Noto Sans CJK KR",
        ]);
        let sel = select_fonts(&available);
        assert_eq!(sel.sans, names(&["Noto Sans CJK JP", "IPAexGothic"]));
        assert_eq!(sel.serif, names(&["Noto Serif CJK JP", "IPAMincho"]));
    }

    #[test]
    fn select_fonts_is_case_insensitive_and_returns_canonical_names() {
        let sel = select_fonts(&["noto sans cjk jp"]);
        assert_eq!(sel.sans, names(&["Noto Sans CJK JP"]));
        assert!(sel.serif.is_empty());
    }

    #[test]
    fn select_fonts_ignores_non_japanese_cjk_families() {
        let sel = select_fonts(&["Noto Sans CJK SC", "Noto Serif CJK KR", "Libertinus Serif"]);
        assert!(sel.is_empty());
    }

    #[test]
    fn missing_warning_only_when_no_japanese_font() {
        assert!(FontSelection::default().missing_warning().is_some());
        let sel = select_fonts(&["IPAGothic"]);
        assert!(sel.missing_warning().is_none());
        let msg = FontSelection::default().missing_warning().unwrap();
        assert!(msg.contains("fonts-noto-cjk"), "{msg}");
    }

    #[test]
    fn parse_typst_fonts_trims_and_skips_blank_lines() {
        let out = "DejaVu Sans Mono\n  Noto Sans CJK JP  \n\nIPAMincho\n";
        assert_eq!(
            parse_typst_fonts(out),
            names(&["DejaVu Sans Mono", "Noto Sans CJK JP", "IPAMincho"])
        );
    }

    #[test]
    fn with_override_replaces_only_the_named_families() {
        let detected = select_fonts(&["Noto Sans CJK JP", "Noto Serif CJK JP"]);

        let sans_only = detected.clone().with_override(&FontOverride {
            sans: Some("Arial".into()),
            serif: None,
        });
        assert_eq!(sans_only.sans, names(&["Arial"]));
        assert_eq!(sans_only.serif, names(&["Noto Serif CJK JP"]));

        let serif_only = detected.with_override(&FontOverride {
            sans: None,
            serif: Some("Georgia".into()),
        });
        assert_eq!(serif_only.sans, names(&["Noto Sans CJK JP"]));
        assert_eq!(serif_only.serif, names(&["Georgia"]));
    }

    #[test]
    fn with_override_default_leaves_the_selection_unchanged() {
        let detected = select_fonts(&["IPAGothic"]);
        assert_eq!(
            detected.clone().with_override(&FontOverride::default()),
            detected
        );
    }

    #[test]
    fn with_override_fills_an_empty_selection() {
        let sel = FontSelection::default().with_override(&FontOverride {
            sans: Some("Arial".into()),
            serif: None,
        });
        assert_eq!(sel.sans, names(&["Arial"]));
        assert!(sel.serif.is_empty());
    }

    #[test]
    fn render_preamble_uses_an_overridden_selection() {
        let fonts = FontSelection::default().with_override(&FontOverride {
            sans: Some("Arial".into()),
            serif: Some("Georgia".into()),
        });
        let out = render_preamble("/t.typ", &CoverMeta::default(), &fonts);
        assert!(out.contains("font-sans: (\"Arial\", ),"), "{out}");
        assert!(out.contains("font-serif: (\"Georgia\", ),"), "{out}");
    }

    #[test]
    fn select_fonts_finds_the_bundled_noto_sans_jp_family() {
        let sel = select_fonts(&["Libertinus Serif", "Noto Sans JP"]);
        assert_eq!(sel.sans, names(&["Noto Sans JP"]));
    }

    #[cfg(feature = "bundled-typst")]
    #[test]
    fn detect_fonts_with_extra_matches_detect_fonts_without_extra() {
        let plain = detect_fonts(Path::new("typst")).unwrap();
        let with = detect_fonts_with_extra(Path::new("typst"), &[]).unwrap();
        assert_eq!(plain, with);
    }

    #[cfg(feature = "bundled-typst")]
    #[test]
    fn detect_fonts_with_extra_rejects_a_file_that_is_not_a_font() {
        let bad = FontData::new("broken.otf", b"nope".to_vec());
        let err = detect_fonts_with_extra(Path::new("typst"), &[bad])
            .unwrap_err()
            .to_string();
        assert!(err.contains("broken.otf"), "{err}");
    }

    #[cfg(all(unix, not(feature = "bundled-typst")))]
    #[test]
    fn detect_fonts_runs_typst_fonts_and_selects() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("typst");
        write_executable_script(
            &fake,
            "[ \"$1\" = fonts ] || exit 9\nprintf 'Noto Sans CJK JP\\nIPAMincho\\n'\n",
        );

        let sel = detect_fonts(&fake).unwrap();

        assert_eq!(sel.sans, names(&["Noto Sans CJK JP"]));
        assert_eq!(sel.serif, names(&["IPAMincho"]));
    }

    #[cfg(all(unix, not(feature = "bundled-typst")))]
    #[test]
    fn detect_fonts_surfaces_a_failing_typst() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("typst");
        write_executable_script(&fake, "echo boom >&2\nexit 2\n");
        let err = detect_fonts(&fake).unwrap_err().to_string();
        assert!(err.contains("boom"), "{err}");
    }

    // --- preamble ---

    #[test]
    fn typst_string_escapes_quotes_backslashes_and_control_chars() {
        assert_eq!(typst_string(r#"a"b\c"#), r#""a\"b\\c""#);
        assert_eq!(typst_string("line1\nline2\ttab"), r#""line1\nline2\ttab""#);
        assert_eq!(typst_string("\u{7}"), r#""\u{7}""#);
        assert_eq!(typst_string("日本語"), "\"日本語\"");
    }

    #[test]
    fn preamble_imports_template_and_passes_metadata_and_fonts() {
        let meta = CoverMeta {
            title: "設計書".into(),
            subtitle: None,
            author: Some("Ryoma".into()),
            date: Some("2026-10-27".into()),
            ..CoverMeta::default()
        };
        let fonts = select_fonts(&["Noto Sans CJK JP", "IPAMincho"]);
        let out = render_preamble("/templates/default.typ", &meta, &fonts);

        assert!(out.starts_with("#import \"/templates/default.typ\": conf\n"));
        assert!(out.contains("#show: conf.with("));
        assert!(out.contains("title: \"設計書\","));
        assert!(out.contains("author: \"Ryoma\","));
        assert!(out.contains("date: \"2026-10-27\","));
        assert!(out.contains("font-sans: (\"Noto Sans CJK JP\", ),"));
        assert!(out.contains("font-serif: (\"IPAMincho\", ),"));
        assert!(!out.contains("subtitle"));
        assert!(out.ends_with(")\n\n"));
    }

    #[test]
    fn preamble_omits_fonts_when_none_detected() {
        let out = render_preamble(
            "/t.typ",
            &CoverMeta {
                title: "T".into(),
                ..CoverMeta::default()
            },
            &FontSelection::default(),
        );
        assert!(!out.contains("font-sans") && !out.contains("font-serif"));
    }

    #[test]
    fn preamble_passes_show_toc_only_when_set() {
        let render = |show_toc| {
            render_preamble(
                "/t.typ",
                &CoverMeta {
                    title: "T".into(),
                    show_toc,
                    ..CoverMeta::default()
                },
                &FontSelection::default(),
            )
        };
        assert!(!render(None).contains("show-toc"));
        assert!(render(Some(false)).contains("  show-toc: false,\n"));
        assert!(render(Some(true)).contains("  show-toc: true,\n"));
    }

    #[test]
    fn preamble_passes_extended_cover_fields_only_when_set() {
        let render = |meta: CoverMeta| render_preamble("/t.typ", &meta, &FontSelection::default());
        let bare = render(CoverMeta {
            title: "T".into(),
            ..CoverMeta::default()
        });
        for key in ["doc-id", "version", "status", "organization"] {
            assert!(!bare.contains(key), "{key} leaked into: {bare}");
        }

        let full = render(CoverMeta {
            title: "T".into(),
            doc_id: Some("doc-1".into()),
            version: Some("1.2".into()),
            status: Some("Draft".into()),
            organization: Some("Acme \"Corp\"".into()),
            ..CoverMeta::default()
        });
        assert!(full.contains("  doc-id: \"doc-1\",\n"), "{full}");
        assert!(full.contains("  version: \"1.2\",\n"), "{full}");
        assert!(full.contains("  status: \"Draft\",\n"), "{full}");
        assert!(
            full.contains("  organization: \"Acme \\\"Corp\\\"\",\n"),
            "{full}"
        );
    }

    #[test]
    fn restrict_to_template_drops_fields_the_conf_signature_lacks() {
        let meta = CoverMeta {
            title: "T".into(),
            doc_id: Some("doc-1".into()),
            version: Some("1".into()),
            status: Some("Draft".into()),
            organization: Some("Acme".into()),
            ..CoverMeta::default()
        };

        // A pre-extension default.typ a project already has on disk.
        let legacy = "#let conf(title: none, subtitle: none, author: none, date: none, doc) = doc";
        let kept = meta.clone().restrict_to_template(legacy);
        assert_eq!(
            kept,
            CoverMeta {
                title: "T".into(),
                ..CoverMeta::default()
            }
        );

        // spec.typ style: doc-id / version / status but no organization.
        let spec_like =
            "#let conf(title: none, doc-id: none, version: none, status: none, doc) = doc";
        let kept = meta.clone().restrict_to_template(spec_like);
        assert_eq!(kept.doc_id.as_deref(), Some("doc-1"));
        assert_eq!(kept.version.as_deref(), Some("1"));
        assert_eq!(kept.status.as_deref(), Some("Draft"));
        assert_eq!(kept.organization, None);

        // `show-status:` is a different parameter from `status:`.
        let lookalike = "#let conf(show-status: true, doc) = doc";
        assert_eq!(meta.clone().restrict_to_template(lookalike).status, None);

        // Every built-in template declares all four, so nothing is dropped.
        for t in BuiltinTemplate::ALL {
            assert_eq!(meta.clone().restrict_to_template(t.source()), meta);
        }
    }

    #[test]
    fn every_builtin_cover_page_renders_the_extended_fields() {
        // default.typ and report.typ show the fields they previously lacked;
        // spec.typ gains the organization line.
        let default_cover = BuiltinTemplate::Default.source();
        let default_cover = default_cover
            .split("#let cover-page(")
            .nth(1)
            .and_then(|r| r.split("// --- Table of contents").next())
            .unwrap();
        for needle in ["doc-id", "version", "status", "organization"] {
            assert!(
                default_cover.contains(needle),
                "default.typ cover lacks {needle}"
            );
        }
        let report = BuiltinTemplate::Report.source();
        let report_cover = report
            .split("#let report-cover(")
            .nth(1)
            .and_then(|r| r.split("#let conf(").next())
            .unwrap();
        for needle in ["doc-id", "version", "status", "organization"] {
            assert!(report_cover.contains(needle), "report cover lacks {needle}");
        }
        let spec = BuiltinTemplate::Spec.source();
        let spec_cover = spec
            .split("#let spec-cover(")
            .nth(1)
            .and_then(|r| r.split("#let conf(").next())
            .unwrap();
        for needle in ["doc-id", "version", "status", "organization"] {
            assert!(spec_cover.contains(needle), "spec cover lacks {needle}");
        }
    }

    #[test]
    fn preamble_passes_the_bundle_document_list_only_when_there_is_one() {
        let render = |documents: Vec<String>| {
            render_preamble(
                "/t.typ",
                &CoverMeta {
                    title: "Bundle".into(),
                    documents,
                    ..CoverMeta::default()
                },
                &FontSelection::default(),
            )
        };
        assert!(!render(vec![]).contains("documents"));
        let out = render(vec!["A \"one\"".into(), "B".into()]);
        assert!(
            out.contains("  documents: (\"A \\\"one\\\"\", \"B\", ),\n"),
            "{out}"
        );
    }

    #[test]
    fn restrict_to_template_drops_the_document_list_an_old_template_lacks() {
        let meta = CoverMeta {
            title: "T".into(),
            documents: vec!["A".into()],
            ..CoverMeta::default()
        };
        let legacy = "#let conf(title: none, doc-id: none, doc) = doc";
        assert!(meta
            .clone()
            .restrict_to_template(legacy)
            .documents
            .is_empty());
        for t in BuiltinTemplate::ALL {
            assert_eq!(meta.clone().restrict_to_template(t.source()), meta);
        }
    }

    #[test]
    fn every_builtin_cover_page_renders_the_bundle_document_list() {
        for (template, cover_fn) in [
            (BuiltinTemplate::Default, "#let cover-page("),
            (BuiltinTemplate::Report, "#let report-cover("),
            (BuiltinTemplate::Spec, "#let spec-cover("),
        ] {
            let src = template.source();
            let cover = src
                .split(cover_fn)
                .nth(1)
                .and_then(|r| r.split("#let conf(").next())
                .unwrap();
            assert!(cover.contains("documents: none"), "{cover_fn}");
            assert!(cover.contains("document-list(documents)"), "{cover_fn}");
        }
    }

    #[test]
    fn report_and_spec_do_not_import_the_document_list_from_default() {
        // A project may keep an older default.typ (never overwritten) beside
        // a freshly generated report/spec; an import of a name the old file
        // lacks would fail to compile.
        for template in [BuiltinTemplate::Report, BuiltinTemplate::Spec] {
            let src = template.source();
            let import = src
                .lines()
                .find(|l| l.starts_with("#import \"default.typ\""))
                .unwrap();
            assert!(!import.contains("document-list"), "{import}");
            assert!(src.contains("#let document-list("));
        }
    }

    #[test]
    fn preamble_cannot_be_broken_out_of_by_metadata() {
        let meta = CoverMeta {
            title: "x\"); #panic(\"pwn".into(),
            ..CoverMeta::default()
        };
        let out = render_preamble("/t.typ", &meta, &FontSelection::default());
        assert!(out.contains(r#"title: "x\"); #panic(\"pwn","#), "{out}");
    }
}
