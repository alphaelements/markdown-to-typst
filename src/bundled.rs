//! The Typst compiler built into the binary (cargo feature `bundled-typst`).
//!
//! Replaces the external `typst` CLI: the generated `.typ` is compiled by
//! `typst` through `typst-as-lib` and exported by `typst-pdf`, in this
//! process. The project root plays the role of `typst compile --root`: every
//! file the document references (the template, project-local template copies,
//! images) is read from the file system below it, so user-customised templates
//! keep working unchanged.
//!
//! Fonts come from the system plus `TYPST_FONT_PATHS` (like the CLI) and from
//! the Latin / math / monospace fonts the CLI embeds as well — without a math
//! font an equation in a passthrough block cannot compile. No CJK font is
//! embedded: a missing Japanese font stays a warning
//! ([`crate::template::FontSelection`]) unless the caller supplies one through
//! [`font_store_with_extra`]. They are listed once per process into a
//! [`FontStore`] that font detection and every compile share, and a font file is
//! read when a document first uses it.
//!
//! Packages (`@preview/...`) are not available: there is no downloader in this
//! build, so a passthrough block importing one fails to compile.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use anyhow::{anyhow, bail, Result};
use typst::diag::{FileResult, Severity, SourceDiagnostic, Warned};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, Source};
use typst::text::{Font, FontBook, FontInfo};
use typst::utils::LazyHash;
use typst::{Library, World, WorldExt};
use typst_as_lib::TypstEngine;
use typst_kit::fonts::FontPath;
use typst_layout::PagedDocument;

use crate::deps::Version;
use crate::types::FontData;

/// Environment variable listing extra font directories; the Typst CLI reads
/// the same one, so existing setups keep working.
///
/// # Examples
///
/// ```
/// assert_eq!(markdown_to_typst::bundled::FONT_PATHS_ENV, "TYPST_FONT_PATHS");
/// ```
pub const FONT_PATHS_ENV: &str = "TYPST_FONT_PATHS";

/// Version of the embedded compiler (fixed by `Cargo.toml` / `Cargo.lock`).
///
/// # Examples
///
/// ```
/// let v = markdown_to_typst::bundled::version();
/// assert!(v.major == 0);
/// ```
pub fn version() -> Version {
    let v = typst::utils::version();
    Version::new(v.major(), v.minor(), v.patch())
}

/// The directories named by a `TYPST_FONT_PATHS`-style value (a `PATH`-style
/// list; empty entries are dropped).
///
/// # Examples
///
/// ```
/// use std::ffi::OsStr;
/// use markdown_to_typst::bundled::font_dirs;
///
/// let dirs = font_dirs(Some(OsStr::new("/fonts/a:/fonts/b")));
/// assert_eq!(dirs.len(), 2);
/// assert!(font_dirs(None).is_empty());
/// ```
pub fn font_dirs(var: Option<&OsStr>) -> Vec<PathBuf> {
    var.map(|v| {
        std::env::split_paths(v)
            .filter(|p| !p.as_os_str().is_empty())
            .collect()
    })
    .unwrap_or_default()
}

/// Where [`FontStore`] looks for fonts.
#[derive(Debug, Clone)]
struct FontSources {
    /// The operating system's font directories.
    system: bool,
    /// Extra directories, searched recursively (`TYPST_FONT_PATHS`).
    dirs: Vec<PathBuf>,
    /// The Latin / math / monospace fonts the Typst CLI embeds.
    embedded: bool,
}

impl FontSources {
    /// What the Typst CLI sees: system fonts, `TYPST_FONT_PATHS`, embedded
    /// fonts.
    fn from_environment() -> Self {
        Self {
            system: true,
            dirs: font_dirs(std::env::var_os(FONT_PATHS_ENV).as_deref()),
            embedded: true,
        }
    }
}

/// A font file, read at most once however many of its faces are used.
#[derive(Debug)]
struct FontFile {
    path: PathBuf,
    data: OnceLock<Option<Bytes>>,
}

impl FontFile {
    fn data(&self) -> Option<Bytes> {
        self.data
            .get_or_init(|| std::fs::read(&self.path).ok().map(Bytes::new))
            .clone()
    }
}

/// One face of the book.
#[derive(Debug)]
enum Face {
    Loaded(Font),
    OnDisk {
        file: Arc<FontFile>,
        index: u32,
        font: OnceLock<Option<Font>>,
    },
}

impl Face {
    /// `None` when the file can no longer be read or parsed. The compiler then
    /// goes on to another font, as the Typst CLI does.
    fn font(&self) -> Option<Font> {
        match self {
            Self::Loaded(font) => Some(font.clone()),
            Self::OnDisk { file, index, font } => {
                font.get_or_init(|| Font::new(file.data()?, *index)).clone()
            }
        }
    }
}

/// Every font the compiler can use, each file read from disk at most once, when
/// one of its faces is first used.
///
/// Neither of the ways `typst-as-lib` offers does that. A font found by its
/// search (`search_fonts_with`) stays a bare path and is read again every time
/// the layout asks for a glyph (a 19 MB CJK collection was read ~1,000 times per
/// export), and fonts handed to it must all be loaded beforehand, which reads
/// every font installed on the system. So the compiler gets its fonts from here
/// ([`WorldWithFonts`]).
///
/// Get the shared instance with [`font_store`].
///
/// # Examples
///
/// ```no_run
/// use markdown_to_typst::bundled::font_store;
///
/// let families = font_store().families();
/// println!("{} font families", families.len());
/// ```
#[derive(Debug)]
pub struct FontStore {
    faces: Vec<Arc<Face>>,
    book: LazyHash<FontBook>,
    all: OnceLock<Vec<Font>>,
}

impl FontStore {
    fn load(sources: &FontSources) -> Self {
        let mut faces = Vec::new();
        if sources.embedded {
            faces.extend(
                typst_kit::fonts::embedded().map(|(font, info)| (Face::Loaded(font), info)),
            );
        }
        let mut found: Vec<(FontPath, FontInfo)> = Vec::new();
        if sources.system {
            found.extend(typst_kit::fonts::system());
        }
        for dir in &sources.dirs {
            found.extend(typst_kit::fonts::scan(dir));
        }
        faces.extend(on_disk(found));
        Self::from_faces(faces.into_iter().map(|(face, info)| (Arc::new(face), info)))
    }

    fn from_faces(entries: impl IntoIterator<Item = (Arc<Face>, FontInfo)>) -> Self {
        let mut book = FontBook::new();
        let mut faces = Vec::new();
        for (face, info) in entries {
            book.push(info);
            faces.push(face);
        }
        Self {
            faces,
            book: LazyHash::new(book),
            all: OnceLock::new(),
        }
    }

    /// The faces of `self` followed by every face of the `extra` font files. The
    /// faces are shared, so a file read through one store is read for both.
    fn extended(&self, extra: &[FontData]) -> Result<Self> {
        let mut faces: Vec<_> = self
            .faces
            .iter()
            .enumerate()
            .filter_map(|(index, face)| Some((face.clone(), self.book.info(index)?.clone())))
            .collect();
        for data in extra {
            let before = faces.len();
            faces.extend(Font::iter(Bytes::new(data.bytes.clone())).map(|font| {
                let info = font.info().clone();
                (Arc::new(Face::Loaded(font)), info)
            }));
            if faces.len() == before {
                bail!("The font file {} is not a valid font", data.name);
            }
        }
        Ok(Self::from_faces(faces))
    }

    /// The font at `index` of [`FontStore::book`], read from disk on first use.
    pub fn font(&self, index: usize) -> Option<Font> {
        self.faces.get(index)?.font()
    }

    /// Every font, in the order of [`FontStore::book`]. The first call reads
    /// every font file; use [`FontStore::font`] for a single one. A font whose
    /// file has become unreadable since the book was made is left out.
    pub fn fonts(&self) -> &[Font] {
        self.all
            .get_or_init(|| self.faces.iter().filter_map(|face| face.font()).collect())
    }

    /// The font book describing the fonts, by the index [`FontStore::font`] takes.
    pub fn book(&self) -> &FontBook {
        &self.book
    }

    /// Family names, sorted and de-duplicated.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use markdown_to_typst::bundled::font_store;
    ///
    /// assert!(font_store().families().windows(2).all(|w| w[0] < w[1]));
    /// ```
    pub fn families(&self) -> Vec<String> {
        let mut families: Vec<String> = self
            .book
            .families()
            .map(|(name, _)| name.to_string())
            .collect();
        families.sort();
        families.dedup();
        families
    }
}

/// The faces a scan found, those of one file (a collection) sharing its data.
fn on_disk(found: Vec<(FontPath, FontInfo)>) -> impl Iterator<Item = (Face, FontInfo)> {
    let mut files: HashMap<PathBuf, Arc<FontFile>> = HashMap::new();
    found.into_iter().map(move |(at, info)| {
        let file = files.entry(at.path.clone()).or_insert_with(|| {
            Arc::new(FontFile {
                path: at.path,
                data: OnceLock::new(),
            })
        });
        let face = Face::OnDisk {
            file: file.clone(),
            index: at.index,
            font: OnceLock::new(),
        };
        (face, info)
    })
}

/// The world of the engine, with the fonts of a [`FontStore`].
struct WorldWithFonts<'a> {
    world: &'a dyn World,
    store: &'a FontStore,
}

impl World for WorldWithFonts<'_> {
    fn library(&self) -> &LazyHash<Library> {
        self.world.library()
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.store.book
    }

    fn main(&self) -> FileId {
        self.world.main()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        self.world.source(id)
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        self.world.file(id)
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.store.font(index)
    }

    fn today(&self, offset: Option<Duration>) -> Option<Datetime> {
        self.world.today(offset)
    }
}

#[cfg(test)]
static GLOBAL_LOADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The process-wide store. Built by the first caller; concurrent callers wait
/// for that one load instead of starting their own. Fonts installed or removed
/// later are not seen until the process restarts (the CLI never sees them
/// mid-run either).
///
/// # Examples
///
/// ```no_run
/// use markdown_to_typst::bundled::font_store;
///
/// let store = font_store();
/// assert!(!store.fonts().is_empty());
/// ```
pub fn font_store() -> &'static FontStore {
    static STORE: OnceLock<FontStore> = OnceLock::new();
    STORE.get_or_init(|| {
        #[cfg(test)]
        GLOBAL_LOADS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        FontStore::load(&FontSources::from_environment())
    })
}

/// A new store holding everything [`font_store`] holds plus the faces of the
/// `extra` font files (for example a bundled Japanese font).
///
/// Unlike [`font_store`] the result is not shared or cached: every call builds
/// one, so keep it for the duration of an export. An `extra` entry that is not
/// a font file is an error naming it.
///
/// # Examples
///
/// ```no_run
/// use markdown_to_typst::bundled::font_store_with_extra;
/// use markdown_to_typst::types::FontData;
///
/// let bytes = std::fs::read("NotoSansJP-Regular.otf")?;
/// let store = font_store_with_extra(&[FontData::new("NotoSansJP-Regular.otf", bytes)])?;
/// assert!(store.families().iter().any(|f| f == "Noto Sans JP"));
/// # Ok::<(), anyhow::Error>(())
/// ```
pub fn font_store_with_extra(extra: &[FontData]) -> Result<FontStore> {
    font_store().extended(extra)
}

/// Every font family the compiler can see (system fonts, `TYPST_FONT_PATHS`
/// and the embedded fonts), sorted and de-duplicated. Replaces parsing
/// `typst fonts`.
///
/// # Examples
///
/// ```no_run
/// let families = markdown_to_typst::bundled::font_families()?;
/// println!("{families:?}");
/// # Ok::<(), anyhow::Error>(())
/// ```
pub fn font_families() -> Result<Vec<String>> {
    Ok(font_store().families())
}

/// [`font_families`] with the families of the `extra` font files added.
///
/// # Examples
///
/// ```no_run
/// let families = markdown_to_typst::bundled::font_families_with_extra(&[])?;
/// println!("{families:?}");
/// # Ok::<(), anyhow::Error>(())
/// ```
pub fn font_families_with_extra(extra: &[FontData]) -> Result<Vec<String>> {
    Ok(font_store_with_extra(extra)?.families())
}

/// Compiles `source` — the main file, living at the root-absolute path
/// `main_path` (`/build/<slug>.typ`) so its relative references
/// resolve as they did for the CLI — to PDF bytes. `root` is the project
/// root. On failure the error text lists Typst's diagnostics (file, line,
/// message), the same information `typst compile` printed.
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use markdown_to_typst::bundled::compile_pdf;
///
/// let pdf = compile_pdf("= Hello\n\nWorld.\n", "/build/hello.typ", Path::new("/project"))?;
/// assert!(pdf.starts_with(b"%PDF"));
/// # Ok::<(), anyhow::Error>(())
/// ```
pub fn compile_pdf(source: &str, main_path: &str, root: &Path) -> Result<Vec<u8>> {
    compile_pdf_with_fonts(source, main_path, root, font_store())
}

/// [`compile_pdf`] with the fonts of `store` instead of the process-wide one,
/// for example a [`font_store_with_extra`] store.
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use markdown_to_typst::bundled::{compile_pdf_with_fonts, font_store_with_extra};
///
/// let store = font_store_with_extra(&[])?;
/// let pdf = compile_pdf_with_fonts("= Hi\n", "/build/hi.typ", Path::new("/project"), &store)?;
/// assert!(pdf.starts_with(b"%PDF"));
/// # Ok::<(), anyhow::Error>(())
/// ```
pub fn compile_pdf_with_fonts(
    source: &str,
    main_path: &str,
    root: &Path,
    store: &FontStore,
) -> Result<Vec<u8>> {
    let engine = TypstEngine::builder()
        .main_file((main_path, source))
        .with_file_system_resolver(root)
        .build();
    let compiled = engine
        .with_world(|world| -> std::result::Result<Vec<u8>, String> {
            let world = &WorldWithFonts { world, store };
            let Warned { output, .. } = typst::compile::<PagedDocument>(world);
            let document = output.map_err(|errors| format_diagnostics(world, &errors))?;
            typst_pdf::pdf(&document, &pdf_options())
                .map_err(|errors| format_diagnostics(world, &errors))
        })
        .map_err(|e| anyhow!("Failed to set up the Typst compiler: {e}"))?;
    compiled.map_err(|diagnostics| anyhow!(diagnostics))
}

fn pdf_options() -> typst_pdf::PdfOptions {
    typst_pdf::PdfOptions::default()
}

/// `error: <message>` plus `at <file>:<line>:<column>` and the hints, one block
/// per diagnostic.
fn format_diagnostics(world: &dyn World, diagnostics: &[SourceDiagnostic]) -> String {
    let mut out = String::new();
    for diagnostic in diagnostics {
        let label = match diagnostic.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("{label}: {}", diagnostic.message));
        if let Some(location) = location(world, diagnostic) {
            out.push_str(&format!("\n  at {location}"));
        }
        for hint in &diagnostic.hints {
            out.push_str(&format!("\n  hint: {}", hint.v));
        }
    }
    out
}

/// `<path>:<line>:<column>` (1-based) of a diagnostic, when it points into a
/// file.
fn location(world: &dyn World, diagnostic: &SourceDiagnostic) -> Option<String> {
    let id = diagnostic.span.id()?;
    let range = world.range(diagnostic.span)?;
    let source = world.source(id).ok()?;
    let (line, column) = source.lines().byte_to_line_column(range.start)?;
    Some(format!(
        "{}:{}:{}",
        id.vpath().get_with_slash(),
        line + 1,
        column + 1
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = "/main.typ";

    #[test]
    fn font_dirs_splits_a_path_style_list_and_drops_empty_entries() {
        let joined = std::env::join_paths(["/a/fonts", "", "/b/fonts"]).unwrap();
        assert_eq!(
            font_dirs(Some(&joined)),
            vec![PathBuf::from("/a/fonts"), PathBuf::from("/b/fonts")]
        );
        assert!(font_dirs(None).is_empty());
        assert!(font_dirs(Some(OsStr::new(""))).is_empty());
    }

    /// Some font file on this machine, to feed the directory search.
    fn any_system_font() -> Option<PathBuf> {
        let roots = [
            "/usr/share/fonts",
            "/usr/local/share/fonts",
            "/System/Library/Fonts",
            "/Library/Fonts",
            "C:\\Windows\\Fonts",
        ];
        let mut pending: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
        while let Some(path) = pending.pop() {
            if path.is_dir() {
                pending.extend(std::fs::read_dir(&path).ok()?.flatten().map(|e| e.path()));
            } else if matches!(
                path.extension().and_then(OsStr::to_str),
                Some("ttf" | "otf")
            ) {
                return Some(path);
            }
        }
        None
    }

    #[test]
    fn embedded_fonts_are_visible_without_any_system_font() {
        // Headless machines have no system fonts; the embedded set (Latin,
        // math, monospace) must still be there so equations compile.
        let none = FontSources {
            system: false,
            dirs: Vec::new(),
            embedded: true,
        };
        let families = FontStore::load(&none).families();
        assert!(
            families.iter().any(|f| f == "Libertinus Serif"),
            "{families:?}"
        );
        assert!(
            families.iter().any(|f| f == "New Computer Modern Math"),
            "{families:?}"
        );
    }

    #[test]
    fn font_families_come_from_the_searched_directories_sorted_and_unique() {
        let Some(font) = any_system_font() else {
            eprintln!("SKIPPED: no .ttf/.otf font on this machine");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(&font, dir.path().join(font.file_name().unwrap())).unwrap();
        std::fs::copy(&font, dir.path().join("copy-of-the-same-font.ttf")).unwrap();
        let sources = FontSources {
            system: false,
            dirs: vec![dir.path().to_path_buf()],
            embedded: false,
        };

        let families = FontStore::load(&sources).families();

        assert!(!families.is_empty(), "the directory's font was not found");
        let mut sorted = families.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(families, sorted, "sorted and unique");
    }

    #[test]
    fn the_store_holds_the_loaded_fonts_and_a_matching_book() {
        let store = FontStore::load(&FontSources {
            system: false,
            dirs: Vec::new(),
            embedded: true,
        });
        assert!(!store.fonts().is_empty());
        for (index, font) in store.fonts().iter().enumerate() {
            assert_eq!(store.book().info(index), Some(font.info()));
        }
    }

    #[test]
    fn without_any_source_the_store_is_empty() {
        let store = FontStore::load(&FontSources {
            system: false,
            dirs: Vec::new(),
            embedded: false,
        });
        assert!(store.fonts().is_empty());
        assert!(store.families().is_empty());
    }

    #[test]
    fn a_missing_font_directory_is_not_an_error() {
        let store = FontStore::load(&FontSources {
            system: false,
            dirs: vec![PathBuf::from("/nonexistent/handoff-fonts")],
            embedded: true,
        });
        assert!(!store.fonts().is_empty());
    }

    #[test]
    fn concurrent_first_use_loads_the_global_store_exactly_once() {
        let addresses: Vec<usize> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| font_store() as *const FontStore as usize))
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert!(addresses.windows(2).all(|w| w[0] == w[1]), "{addresses:?}");
        assert_eq!(GLOBAL_LOADS.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn font_families_and_compile_share_the_one_store() {
        let before = GLOBAL_LOADS.load(std::sync::atomic::Ordering::SeqCst);
        let families = font_families().unwrap();
        let root = tempfile::tempdir().unwrap();
        compile_pdf("= Hello", MAIN, root.path()).unwrap();
        assert_eq!(families, font_families().unwrap());
        assert!(
            GLOBAL_LOADS.load(std::sync::atomic::Ordering::SeqCst) <= before.max(1),
            "the store was built more than once"
        );
    }

    #[test]
    fn compiles_a_document_to_pdf_bytes() {
        let root = tempfile::tempdir().unwrap();
        let pdf = compile_pdf("= Hello\n\nWorld", MAIN, root.path()).unwrap();
        assert!(pdf.starts_with(b"%PDF-"), "not a PDF");
    }

    #[test]
    fn an_equation_compiles_thanks_to_the_embedded_math_font() {
        let root = tempfile::tempdir().unwrap();
        let pdf = compile_pdf("$ x^2 + y^2 = z^2 $", MAIN, root.path()).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
    }

    #[test]
    fn imports_resolve_below_the_project_root() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("lib")).unwrap();
        std::fs::write(
            root.path().join("lib/greet.typ"),
            "#let greet(who) = [Hello #who]",
        )
        .unwrap();
        let source = "#import \"/lib/greet.typ\": greet\n#greet(\"root\")";
        let pdf = compile_pdf(source, MAIN, root.path()).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
    }

    #[test]
    fn a_missing_import_is_an_error_naming_the_file() {
        let root = tempfile::tempdir().unwrap();
        let err = compile_pdf("#import \"/lib/none.typ\": x", MAIN, root.path())
            .unwrap_err()
            .to_string();
        assert!(err.starts_with("error:"), "{err}");
        assert!(err.contains("none.typ"), "{err}");
    }

    #[test]
    fn errors_carry_file_line_column_and_message() {
        let root = tempfile::tempdir().unwrap();
        let err = compile_pdf("= Title\n\n#no-such-function()", MAIN, root.path())
            .unwrap_err()
            .to_string();
        assert!(err.contains("error: unknown variable"), "{err}");
        assert!(err.contains("at /main.typ:3:2"), "{err}");
    }

    /// A real font file for the extra-fonts API: the first embedded font.
    fn embedded_font_data() -> (FontData, String) {
        let (font, _) = typst_kit::fonts::embedded().next().unwrap();
        let family = font.info().family.clone();
        (FontData::new("embedded.otf", font.data().to_vec()), family)
    }

    fn only_extra(extra: &[FontData]) -> Result<FontStore> {
        let empty = FontStore::load(&FontSources {
            system: false,
            dirs: Vec::new(),
            embedded: false,
        });
        empty.extended(extra)
    }

    #[test]
    fn extra_fonts_are_added_to_the_store() {
        let (data, family) = embedded_font_data();
        let store = only_extra(std::slice::from_ref(&data)).unwrap();
        assert_eq!(store.families(), vec![family]);
        assert!(!store.fonts().is_empty());
        for (index, font) in store.fonts().iter().enumerate() {
            assert_eq!(store.book().info(index), Some(font.info()));
        }
    }

    #[test]
    fn no_extra_fonts_leave_the_global_store_unchanged() {
        let store = font_store_with_extra(&[]).unwrap();
        assert_eq!(store.families(), font_store().families());
        assert_eq!(store.fonts().len(), font_store().fonts().len());
    }

    #[test]
    fn font_store_with_extra_keeps_the_global_fonts_and_appends_the_extra_ones() {
        let (data, family) = embedded_font_data();
        let store = font_store_with_extra(std::slice::from_ref(&data)).unwrap();
        assert!(store.fonts().len() > font_store().fonts().len());
        assert!(store.families().contains(&family));
        for family in font_store().families() {
            assert!(store.families().contains(&family), "{family} was lost");
        }
    }

    #[test]
    fn font_store_with_extra_builds_a_fresh_store_every_call() {
        let a = font_store_with_extra(&[]).unwrap();
        let b = font_store_with_extra(&[]).unwrap();
        assert!(!std::ptr::eq(&a, &b));
        assert!(!std::ptr::eq(&a, font_store()));
    }

    #[test]
    fn invalid_font_bytes_are_an_error_naming_the_font() {
        let bad = FontData::new("broken.otf", b"not a font".to_vec());
        let err = font_store_with_extra(&[bad]).unwrap_err().to_string();
        assert!(err.contains("broken.otf"), "{err}");
    }

    #[test]
    fn an_empty_font_file_is_an_error() {
        let err = only_extra(&[FontData::new("empty.ttf", Vec::new())])
            .unwrap_err()
            .to_string();
        assert!(err.contains("empty.ttf"), "{err}");
    }

    #[test]
    fn font_families_with_extra_lists_the_extra_family() {
        let (data, family) = embedded_font_data();
        let families = font_families_with_extra(std::slice::from_ref(&data)).unwrap();
        assert!(families.contains(&family));
        let mut sorted = families.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(families, sorted);
    }

    #[test]
    fn compile_pdf_with_fonts_uses_the_given_store() {
        let (data, _) = embedded_font_data();
        let store = font_store_with_extra(&[data]).unwrap();
        let root = tempfile::tempdir().unwrap();
        let pdf = compile_pdf_with_fonts("= Hello", MAIN, root.path(), &store).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
    }

    #[test]
    fn version_is_the_embedded_compiler_release() {
        let v = version();
        assert!(v >= Version::new(0, 12, 0), "{v}");
    }

    /// A store with the first embedded font as a file on disk, twice.
    fn store_on_disk(dir: &Path) -> (FontStore, String) {
        let (data, family) = embedded_font_data();
        std::fs::write(dir.join("a.otf"), &data.bytes).unwrap();
        std::fs::write(dir.join("b.otf"), &data.bytes).unwrap();
        let store = FontStore::load(&FontSources {
            system: false,
            dirs: vec![dir.to_path_buf()],
            embedded: false,
        });
        (store, family)
    }

    fn files_read(store: &FontStore) -> usize {
        let read = |face: &&Arc<Face>| match &***face {
            Face::Loaded(_) => false,
            Face::OnDisk { file, .. } => file.data.get().is_some(),
        };
        store.faces.iter().filter(read).count()
    }

    #[test]
    fn listing_the_families_reads_no_font_file_into_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let (store, family) = store_on_disk(dir.path());
        assert_eq!(store.families(), vec![family]);
        assert_eq!(store.faces.len(), 2);
        assert_eq!(files_read(&store), 0);
    }

    #[test]
    fn a_compile_reads_only_the_font_it_uses() {
        let dir = tempfile::tempdir().unwrap();
        let (store, family) = store_on_disk(dir.path());
        let root = tempfile::tempdir().unwrap();
        let source = format!("#set text(font: \"{family}\")\nHello");
        let pdf = compile_pdf_with_fonts(&source, MAIN, root.path(), &store).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert_eq!(files_read(&store), 1);
    }

    #[test]
    fn the_faces_of_a_collection_share_one_read() {
        let info = embedded_font_data().0;
        let info = Font::new(Bytes::new(info.bytes), 0).unwrap().info().clone();
        let face = |index| FontPath {
            path: PathBuf::from("/fonts/all.ttc"),
            index,
        };
        let faces: Vec<_> = on_disk(vec![(face(0), info.clone()), (face(1), info)]).collect();
        let file = |n: usize| match &faces[n].0 {
            Face::OnDisk { file, .. } => file.clone(),
            Face::Loaded(_) => panic!("on disk"),
        };
        assert!(Arc::ptr_eq(&file(0), &file(1)));
    }

    #[test]
    fn a_font_file_removed_after_the_scan_is_not_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let (store, _) = store_on_disk(dir.path());
        std::fs::remove_file(dir.path().join("a.otf")).unwrap();
        std::fs::remove_file(dir.path().join("b.otf")).unwrap();
        assert!(store.font(0).is_none());
        assert!(store.fonts().is_empty());
        let root = tempfile::tempdir().unwrap();
        assert!(compile_pdf_with_fonts("Hello", MAIN, root.path(), &store).is_ok());
    }
}
