//! Shared value types for the PDF export pipeline.
//!
//! Every non-fatal problem found while converting a document is reported as a
//! [`PdfWarning`] instead of aborting the export, and the whole list is handed
//! back to the caller next to the result, so an application can show it to its
//! users or serialize it (the types implement [`serde::Serialize`]).

use serde::Serialize;

/// Machine-readable category of a [`PdfWarning`]. Serialized as `snake_case`
/// so clients can branch on `code` without parsing `message`.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::types::PdfWarningCode;
///
/// let json = serde_json::to_string(&PdfWarningCode::ImageNotFound).unwrap();
/// assert_eq!(json, "\"image_not_found\"");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PdfWarningCode {
    /// An image reference points at a file that does not exist. The converter
    /// emits the path as placeholder text.
    ImageNotFound,
    /// An image reference uses a format other than SVG / PNG / JPEG, or a
    /// remote URL, which Typst cannot embed.
    ImageUnsupported,
    /// An image reference resolves outside the project root, so Typst could
    /// not read it and it is not embedded.
    ImageOutsideProject,
    /// Raw HTML in the Markdown has no Typst equivalent and is emitted as
    /// literal text.
    HtmlNotSupported,
    /// A Mermaid block could not be rendered (for example `mmdc` is not
    /// installed) and was kept as a code block.
    MermaidUnavailable,
    /// A Mermaid block has a syntax error and was kept as a code block.
    MermaidSyntaxError,
    /// Typst reports no Japanese-capable font, so Japanese text would render
    /// as missing-glyph boxes.
    JapaneseFontMissing,
    /// The output directory is not git-ignored, so generated files could be
    /// committed by accident.
    ///
    /// The wire name stays `exports_not_gitignored` so clients written
    /// against earlier releases keep matching it.
    #[serde(rename = "exports_not_gitignored")]
    OutputNotGitignored,
    /// The selected template predates a feature the export needs (a `conf`
    /// parameter it does not declare), so that part of the output is left out
    /// (for example the bundle cover's document list).
    TemplateOutdated,
    /// The selected template's `conf` has no `..rest` argument sink (diagnostic
    /// `W_DOC_007`), so front matter keys added after the template was written
    /// are not passed to it and are ignored.
    TemplateNoRest,
    /// The requirement meta blocks of an enriched export could not be built
    /// (the data failed to load), so the export is plain.
    EnrichUnavailable,
}

/// One structured, non-fatal problem found during export.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::types::{PdfWarning, PdfWarningCode};
///
/// let warning = PdfWarning::new(PdfWarningCode::ImageNotFound, "image not found")
///     .with_detail("img/logo.png");
/// assert_eq!(warning.code, PdfWarningCode::ImageNotFound);
/// assert_eq!(warning.detail.as_deref(), Some("img/logo.png"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PdfWarning {
    /// Machine-readable category.
    pub code: PdfWarningCode,
    /// Human-readable explanation.
    pub message: String,
    /// The offending value (image path, HTML snippet, ...), when there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl PdfWarning {
    /// A warning without a detail value.
    pub fn new(code: PdfWarningCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            detail: None,
        }
    }

    /// Attaches the offending value (image path, HTML snippet, ...).
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

/// Output of [`crate::convert::markdown_to_typst`].
///
/// # Examples
///
/// ```
/// use markdown_to_typst::types::ConversionResult;
///
/// let result = ConversionResult::default();
/// assert!(result.typst.is_empty() && result.warnings.is_empty());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConversionResult {
    /// Typst markup for the document *body* (no template, no `#import`).
    ///
    /// Image paths inside it are project-root-absolute (`/docs/a.png`), so the
    /// `typst compile` invocation must pass `--root <project_root>`.
    pub typst: String,
    /// Non-fatal problems found while converting.
    pub warnings: Vec<PdfWarning>,
}

/// A font file handed to the PDF pipeline by the caller, on top of the fonts
/// Typst finds on its own.
///
/// Only a `bundled-typst` build compiles with these fonts; the external Typst
/// CLI cannot be given in-memory fonts and ignores them.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::types::FontData;
///
/// let font = FontData::new("NotoSansJP-Regular.otf", vec![0, 1, 2]);
/// assert_eq!(font.name, "NotoSansJP-Regular.otf");
/// assert_eq!(font.bytes.len(), 3);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontData {
    /// Label for diagnostics, normally the font's file name.
    pub name: String,
    /// The raw `.ttf` / `.otf` / `.ttc` file contents.
    pub bytes: Vec<u8>,
}

impl FontData {
    /// A font file read into memory.
    pub fn new(name: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self {
            name: name.into(),
            bytes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_data_keeps_its_name_and_bytes() {
        let font = FontData::new("a.otf", vec![1, 2, 3]);
        assert_eq!(font.name, "a.otf");
        assert_eq!(font.bytes, [1, 2, 3]);
        assert_eq!(font.clone(), font);
    }

    #[test]
    fn warning_serializes_with_snake_case_code_and_optional_detail() {
        let plain = PdfWarning::new(PdfWarningCode::ImageNotFound, "missing");
        assert_eq!(
            serde_json::to_value(&plain).unwrap(),
            serde_json::json!({"code": "image_not_found", "message": "missing"})
        );
        let detailed = PdfWarning::new(PdfWarningCode::OutputNotGitignored, "m").with_detail("d");
        assert_eq!(
            serde_json::to_value(&detailed).unwrap(),
            serde_json::json!({"code": "exports_not_gitignored", "message": "m", "detail": "d"})
        );
    }

    #[test]
    fn conversion_result_defaults_to_empty() {
        let result = ConversionResult::default();
        assert!(result.typst.is_empty());
        assert!(result.warnings.is_empty());
    }
}
