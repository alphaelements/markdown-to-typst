//! Third-party tool detection for PDF export.
//!
//! This crate does not bundle Mermaid CLI or a headless Chrome: it
//! only *finds* what the user installed, checks the version, and —
//! when something is missing or too old — produces an error that names the
//! tool, the required version and how to install it.
//!
//! The Typst compiler is the one exception: a build
//! with the `bundled-typst` cargo feature compiles it into the binary, so
//! Typst is no longer a required external tool there and [`detect`] reports it
//! as found at [`BUNDLED_TYPST_PATH`]. Without the feature the Typst CLI is
//! found and checked like the other tools.
//!
//! | Tool                   | Binary                                  | License                      | Needed for                                  |
//! |------------------------|-----------------------------------------|------------------------------|---------------------------------------------|
//! | Typst CLI              | `typst`                                 | Apache-2.0                   | every export (required without `bundled-typst`) |
//! | Mermaid CLI            | `mmdc`                                  | MIT                          | Mermaid diagrams                            |
//! | chrome-headless-shell  | `chrome-headless-shell` / Chrome family | Chromium (BSD-3-Clause) etc. | `mmdc` rendering                            |
//!
//! Mermaid CLI and Chrome are optional: without them Mermaid blocks degrade to
//! code blocks with a warning, so callers should use
//! [`require`] for Typst and [`detect`] for the others.
//!
//! Each binary can be pinned with an environment variable
//! (`M2T_TYPST_BIN`, `M2T_MMDC_BIN`, `M2T_CHROME_BIN`), which wins over the
//! `PATH` search. The older `HANDOFF_TYPST_BIN`, `HANDOFF_MMDC_BIN` and
//! `HANDOFF_CHROME_BIN` names are still read when the `M2T_*` variable is unset.
//! The Typst variable is deprecated and ignored in a `bundled-typst` build (a
//! warning is printed once).

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Path [`detect`] reports for Typst in a `bundled-typst` build. It is a label,
/// not a file: nothing is spawned, the compiler runs inside this process.
pub const BUNDLED_TYPST_PATH: &str = "<bundled typst>";

/// A third-party tool the PDF pipeline can call.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::deps::Tool;
///
/// assert_eq!(Tool::Mmdc.spec().binaries, ["mmdc"]);
/// assert_eq!(Tool::ALL.len(), 3);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// The Typst compiler (`typst`).
    Typst,
    /// Mermaid CLI (`mmdc`), used to render Mermaid diagrams to SVG.
    Mmdc,
    /// A headless Chrome that `mmdc` drives.
    ChromeHeadlessShell,
}

/// A `major.minor.patch` version. Missing components parse as 0.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::deps::Version;
///
/// assert!(Version::new(0, 13, 1) > Version::new(0, 12, 0));
/// assert_eq!(Version::new(1, 2, 3).to_string(), "1.2.3");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    /// Major component.
    pub major: u32,
    /// Minor component.
    pub minor: u32,
    /// Patch component.
    pub patch: u32,
}

impl Version {
    /// Builds a version from its components.
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Static description of a [`Tool`].
///
/// Read it through [`Tool::spec`]; the values are fixed per tool.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::deps::Tool;
///
/// let spec = Tool::Typst.spec();
/// assert_eq!(spec.env_var, "M2T_TYPST_BIN");
/// assert_eq!(spec.legacy_env_var, "HANDOFF_TYPST_BIN");
/// ```
#[derive(Debug)]
pub struct ToolSpec {
    /// Name shown in messages.
    pub display_name: &'static str,
    /// Executable names tried in order on `PATH`.
    pub binaries: &'static [&'static str],
    /// Environment variable that pins the executable path.
    pub env_var: &'static str,
    /// Older name of [`env_var`](Self::env_var), still honoured when the
    /// primary variable is unset or empty.
    pub legacy_env_var: &'static str,
    /// Arguments that make the tool print its version.
    pub version_args: &'static [&'static str],
    /// Minimum supported version; `None` = any version is accepted.
    pub min_version: Option<Version>,
    /// License of the tool, recorded for compatibility checks.
    pub license: &'static str,
    /// `true`: the export cannot proceed without it. `false`: the pipeline
    /// degrades gracefully (with a warning) when it is absent.
    pub required: bool,
    /// Human-readable install instructions, one per line.
    ///
    /// Human-readable install instructions, one per line.
    pub install: &'static str,
}

const TYPST: ToolSpec = ToolSpec {
    display_name: "Typst CLI",
    binaries: &["typst"],
    env_var: "M2T_TYPST_BIN",
    legacy_env_var: "HANDOFF_TYPST_BIN",
    version_args: &["--version"],
    min_version: Some(Version::new(0, 12, 0)),
    license: "Apache-2.0",
    // The compiler built into a `bundled-typst` binary needs no install.
    required: !cfg!(feature = "bundled-typst"),
    install: "  macOS:   brew install typst\n  Linux:   snap install typst, or download a release from https://github.com/typst/typst/releases\n  Windows: winget install --id Typst.Typst\n  Any OS:  cargo install --locked typst-cli",
};

const MMDC: ToolSpec = ToolSpec {
    display_name: "Mermaid CLI (mmdc)",
    binaries: &["mmdc"],
    env_var: "M2T_MMDC_BIN",
    legacy_env_var: "HANDOFF_MMDC_BIN",
    version_args: &["--version"],
    min_version: Some(Version::new(10, 0, 0)),
    license: "MIT",
    required: false,
    install: "  npm install -g @mermaid-js/mermaid-cli\n  (mmdc drives a headless Chrome: see chrome-headless-shell below)",
};

const CHROME: ToolSpec = ToolSpec {
    display_name: "chrome-headless-shell",
    binaries: &[
        "chrome-headless-shell",
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
    ],
    env_var: "M2T_CHROME_BIN",
    legacy_env_var: "HANDOFF_CHROME_BIN",
    version_args: &["--version"],
    min_version: None,
    license: "Chromium (BSD-3-Clause and bundled third-party licenses)",
    required: false,
    install: "  npx puppeteer browsers install chrome-headless-shell\n  or install Google Chrome / Chromium with your OS package manager",
};

impl Tool {
    /// Every tool, in detection order.
    pub const ALL: [Tool; 3] = [Tool::Typst, Tool::Mmdc, Tool::ChromeHeadlessShell];

    /// The static description of this tool.
    pub fn spec(self) -> &'static ToolSpec {
        match self {
            Tool::Typst => &TYPST,
            Tool::Mmdc => &MMDC,
            Tool::ChromeHeadlessShell => &CHROME,
        }
    }
}

/// Outcome of looking for one tool.
///
/// # Examples
///
/// ```
/// use std::ffi::OsStr;
/// use markdown_to_typst::deps::{detect_in, Tool, ToolStatus};
///
/// // An empty `PATH` finds nothing.
/// assert_eq!(detect_in(Tool::Mmdc, OsStr::new(""), None), ToolStatus::NotFound);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolStatus {
    /// Usable. `version` is `None` when the tool ran but its output held no
    /// parsable version; that cannot be checked against the minimum, so the
    /// tool is accepted rather than rejected on a guess.
    Found {
        /// Where the executable was found.
        path: PathBuf,
        /// Parsed version, when the tool printed one.
        version: Option<Version>,
    },
    /// Found, but older than the supported minimum.
    TooOld {
        /// Where the executable was found.
        path: PathBuf,
        /// The version that was found.
        version: Version,
        /// The minimum supported version.
        min: Version,
    },
    /// An executable was located but could not be run to read its version.
    Unusable {
        /// The executable that failed to run.
        path: PathBuf,
        /// Why running it failed.
        reason: String,
    },
    /// No executable was found.
    NotFound,
}

/// A tool that is installed and usable.
///
/// Returned by [`require`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolInstall {
    /// Where the executable lives.
    pub path: PathBuf,
    /// Parsed version, when the tool printed one.
    pub version: Option<Version>,
}

/// Why [`require`] failed. `Display` is the user-facing message: it names the
/// tool, the required version and the install instructions.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::deps::{DepError, Tool, ToolStatus};
///
/// let err = DepError { tool: Tool::Mmdc, status: ToolStatus::NotFound };
/// assert!(err.to_string().contains("npm install -g @mermaid-js/mermaid-cli"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepError {
    /// The tool that could not be used.
    pub tool: Tool,
    /// Why it could not be used.
    pub status: ToolStatus,
}

impl fmt::Display for DepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let spec = self.tool.spec();
        let min = spec
            .min_version
            .map_or_else(|| "any version".to_string(), |v| format!("{v} or newer"));
        match &self.status {
            ToolStatus::NotFound => write!(
                f,
                "{} is not installed (required: {min}; binary: {}; override with ${}).",
                spec.display_name,
                spec.binaries.join(" | "),
                spec.env_var
            )?,
            ToolStatus::TooOld {
                path,
                version,
                min: required,
            } => write!(
                f,
                "{} {version} at {} is too old (required: {required} or newer).",
                spec.display_name,
                path.display()
            )?,
            ToolStatus::Unusable { path, reason } => write!(
                f,
                "{} at {} could not be run: {reason} (required: {min}).",
                spec.display_name,
                path.display()
            )?,
            ToolStatus::Found { .. } => write!(f, "{} is available.", spec.display_name)?,
        }
        write!(f, "\nInstall / upgrade:\n{}", spec.install)
    }
}

impl std::error::Error for DepError {}

/// Extract the first `X.Y[.Z]` version from a tool's `--version` output
/// (`typst 0.13.1 (abc)`, `11.16.0`, `Google Chrome 150.0.7871.46`,
/// `HeadlessChrome/120.0.1`).
///
/// # Examples
///
/// ```
/// use markdown_to_typst::deps::{parse_version, Version};
///
/// assert_eq!(parse_version("typst 0.13.1 (abc)"), Some(Version::new(0, 13, 1)));
/// assert_eq!(parse_version("no version here"), None);
/// ```
pub fn parse_version(output: &str) -> Option<Version> {
    output
        .split(|c: char| c.is_whitespace() || c == '/' || c == '(' || c == ')')
        .find_map(|token| {
            let token = token.trim_start_matches('v');
            let mut parts = token.split('.');
            let major = parts.next()?.parse().ok()?;
            // A bare integer ("12") is not a version; require at least X.Y.
            let minor = parts.next()?.parse().ok()?;
            let patch = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
            Some(Version::new(major, minor, patch))
        })
}

/// Search `path_var` (a `PATH`-style list) for the first executable called
/// one of `names`. Names are tried in order, directories in order within each
/// name, so an earlier name always wins over a later one.
///
/// # Examples
///
/// ```
/// use std::ffi::OsStr;
/// use markdown_to_typst::deps::find_in_path;
///
/// assert_eq!(find_in_path(&["definitely-not-installed"], OsStr::new("")), None);
/// ```
pub fn find_in_path(names: &[&str], path_var: &OsStr) -> Option<PathBuf> {
    let suffixes: &[&str] = if cfg!(windows) {
        &["", ".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    let dirs: Vec<PathBuf> = std::env::split_paths(path_var).collect();
    for name in names {
        for dir in &dirs {
            for suffix in suffixes {
                let candidate = dir.join(format!("{name}{suffix}"));
                if is_executable(&candidate) {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// The executable pinned for `spec` by the environment, read through `get`.
/// The `M2T_*` variable wins; the legacy `HANDOFF_*` one is the fallback. An
/// empty value counts as unset, so an exported-but-blank new variable does not
/// shadow a legacy one.
fn env_override_with(spec: &ToolSpec, get: impl Fn(&str) -> Option<OsString>) -> Option<OsString> {
    [spec.env_var, spec.legacy_env_var]
        .into_iter()
        .filter_map(get)
        .find(|value| !value.is_empty())
}

/// Locate and version-check `tool` using the process environment
/// (`PATH` and the tool's override variable).
///
/// The override is read from `M2T_<TOOL>_BIN`, falling back to the legacy
/// `HANDOFF_<TOOL>_BIN` name.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::deps::{detect, Tool, ToolStatus};
///
/// match detect(Tool::Mmdc) {
///     ToolStatus::Found { path, .. } => println!("mmdc at {}", path.display()),
///     other => println!("mmdc unavailable: {other:?}"),
/// }
/// ```
pub fn detect(tool: Tool) -> ToolStatus {
    let spec = tool.spec();
    let override_path = env_override_with(spec, |name| std::env::var_os(name));
    #[cfg(feature = "bundled-typst")]
    if tool == Tool::Typst {
        return bundled_typst_status(override_path.as_deref());
    }
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    detect_in(tool, &path_var, override_path.as_deref())
}

/// The compiler is part of this binary: always found, whatever `PATH` and
/// `M2T_TYPST_BIN` (or its legacy name) say. A set variable earns a one-time
/// deprecation warning instead of being honoured.
#[cfg(feature = "bundled-typst")]
fn bundled_typst_status(override_path: Option<&OsStr>) -> ToolStatus {
    static WARNED: std::sync::Once = std::sync::Once::new();
    if let Some(message) = typst_bin_deprecation(override_path) {
        // stderr: stdout carries the MCP protocol.
        WARNED.call_once(|| eprintln!("warning: {message}"));
    }
    ToolStatus::Found {
        path: PathBuf::from(BUNDLED_TYPST_PATH),
        version: Some(crate::bundled::version()),
    }
}

/// The deprecation notice for a set `M2T_TYPST_BIN` (`None` when unset or
/// empty).
///
/// # Examples
///
/// ```
/// use std::ffi::OsStr;
/// use markdown_to_typst::deps::typst_bin_deprecation;
///
/// assert!(typst_bin_deprecation(Some(OsStr::new("/opt/typst"))).is_some());
/// assert_eq!(typst_bin_deprecation(None), None);
/// ```
#[cfg(feature = "bundled-typst")]
pub fn typst_bin_deprecation(override_path: Option<&OsStr>) -> Option<String> {
    let value = override_path.filter(|p| !p.is_empty())?;
    Some(format!(
        "${} ({}) is deprecated and ignored: this build has the Typst compiler built in.",
        TYPST.env_var,
        Path::new(value).display()
    ))
}

/// [`detect`] with the environment passed in, for deterministic tests and for
/// callers that resolve configuration themselves. `override_path`, when set
/// and non-empty, is used instead of searching `path_var` (a bare name in it
/// is still looked up on `path_var`).
///
/// # Examples
///
/// ```
/// use std::ffi::OsStr;
/// use markdown_to_typst::deps::{detect_in, Tool, ToolStatus};
///
/// let status = detect_in(Tool::Typst, OsStr::new(""), None);
/// assert_eq!(status, ToolStatus::NotFound);
/// ```
pub fn detect_in(tool: Tool, path_var: &OsStr, override_path: Option<&OsStr>) -> ToolStatus {
    let spec = tool.spec();
    let located = match override_path.filter(|p| !p.is_empty()) {
        Some(p) => {
            let p = Path::new(p);
            // `Path::components` drops a leading `./`, so test the raw text.
            if p.to_string_lossy().contains(std::path::is_separator) {
                if is_executable(p) {
                    Some(p.to_path_buf())
                } else {
                    return ToolStatus::Unusable {
                        path: p.to_path_buf(),
                        reason: format!(
                            "${} points to a file that is not executable",
                            spec.env_var
                        ),
                    };
                }
            } else {
                find_in_path(&[&p.to_string_lossy()], path_var)
            }
        }
        None => find_in_path(spec.binaries, path_var),
    };
    let Some(path) = located else {
        return ToolStatus::NotFound;
    };
    classify(spec, path)
}

fn classify(spec: &ToolSpec, path: PathBuf) -> ToolStatus {
    let output = match Command::new(&path).args(spec.version_args).output() {
        Ok(o) => o,
        Err(e) => {
            return ToolStatus::Unusable {
                path,
                reason: e.to_string(),
            }
        }
    };
    if !output.status.success() {
        return ToolStatus::Unusable {
            path,
            reason: format!("`--version` exited with {}", output.status),
        };
    }
    // Some tools print the version on stderr; read both.
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push('\n');
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    let version = parse_version(&text);
    match (version, spec.min_version) {
        (Some(version), Some(min)) if version < min => ToolStatus::TooOld { path, version, min },
        _ => ToolStatus::Found { path, version },
    }
}

/// [`detect`] `tool`, turning anything but a usable install into a
/// [`DepError`] whose message carries the install instructions.
///
/// # Examples
///
/// ```
/// use markdown_to_typst::deps::{require, Tool};
///
/// if let Err(err) = require(Tool::Typst) {
///     // The message names the tool, the required version and how to install it.
///     eprintln!("{err}");
/// }
/// ```
pub fn require(tool: Tool) -> Result<ToolInstall, DepError> {
    into_result(tool, detect(tool))
}

fn into_result(tool: Tool, status: ToolStatus) -> Result<ToolInstall, DepError> {
    match status {
        ToolStatus::Found { path, version } => Ok(ToolInstall { path, version }),
        status => Err(DepError { tool, status }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn parse_version_handles_each_tools_output() {
        assert_eq!(
            parse_version("typst 0.13.1 (8ace67d9)"),
            Some(Version::new(0, 13, 1))
        );
        assert_eq!(parse_version("11.16.0\n"), Some(Version::new(11, 16, 0)));
        assert_eq!(
            parse_version("Google Chrome 150.0.7871.46 "),
            Some(Version::new(150, 0, 7871))
        );
        assert_eq!(
            parse_version("HeadlessChrome/120.0.6099.109"),
            Some(Version::new(120, 0, 6099))
        );
        assert_eq!(parse_version("typst v0.12"), Some(Version::new(0, 12, 0)));
    }

    #[test]
    fn parse_version_rejects_output_without_a_version() {
        assert_eq!(parse_version(""), None);
        assert_eq!(parse_version("no version here"), None);
        assert_eq!(parse_version("build 12"), None);
    }

    #[test]
    fn versions_order_numerically_not_lexically() {
        assert!(Version::new(0, 9, 0) < Version::new(0, 12, 0));
        assert!(Version::new(10, 0, 0) > Version::new(9, 99, 99));
        assert_eq!(Version::new(0, 12, 0).to_string(), "0.12.0");
    }

    #[test]
    fn license_and_requirement_table_matches_requirements() {
        assert_eq!(Tool::Typst.spec().license, "Apache-2.0");
        assert_eq!(Tool::Mmdc.spec().license, "MIT");
        assert!(Tool::ChromeHeadlessShell
            .spec()
            .license
            .contains("Chromium"));
        // The built-in compiler needs no install: Typst is not a required
        // external tool in a `bundled-typst` build.
        assert_eq!(
            Tool::Typst.spec().required,
            !cfg!(feature = "bundled-typst")
        );
        assert!(!Tool::Mmdc.spec().required);
        assert!(Tool::Typst.spec().min_version.is_some());
        assert!(Tool::Mmdc.spec().min_version.is_some());
    }

    #[test]
    fn not_found_error_names_tool_version_and_install_steps() {
        let err = DepError {
            tool: Tool::Typst,
            status: ToolStatus::NotFound,
        };
        let msg = err.to_string();
        assert!(msg.contains("Typst CLI"), "{msg}");
        assert!(msg.contains("0.12.0 or newer"), "{msg}");
        assert!(msg.contains("brew install typst"), "{msg}");
        assert!(msg.contains("M2T_TYPST_BIN"), "{msg}");
    }

    #[test]
    fn env_vars_are_m2t_prefixed_with_a_handoff_legacy_name() {
        let names: Vec<(&str, &str)> = Tool::ALL
            .iter()
            .map(|t| (t.spec().env_var, t.spec().legacy_env_var))
            .collect();
        assert_eq!(
            names,
            [
                ("M2T_TYPST_BIN", "HANDOFF_TYPST_BIN"),
                ("M2T_MMDC_BIN", "HANDOFF_MMDC_BIN"),
                ("M2T_CHROME_BIN", "HANDOFF_CHROME_BIN"),
            ]
        );
    }

    #[test]
    fn env_override_prefers_the_m2t_variable_over_the_legacy_one() {
        let get = |name: &str| match name {
            "M2T_MMDC_BIN" => Some(OsString::from("/new/mmdc")),
            "HANDOFF_MMDC_BIN" => Some(OsString::from("/old/mmdc")),
            _ => None,
        };
        assert_eq!(
            env_override_with(Tool::Mmdc.spec(), get),
            Some(OsString::from("/new/mmdc"))
        );
    }

    #[test]
    fn env_override_falls_back_to_the_legacy_variable() {
        let get = |name: &str| (name == "HANDOFF_MMDC_BIN").then(|| OsString::from("/old/mmdc"));
        assert_eq!(
            env_override_with(Tool::Mmdc.spec(), get),
            Some(OsString::from("/old/mmdc"))
        );
    }

    #[test]
    fn env_override_skips_an_empty_m2t_variable() {
        let get = |name: &str| match name {
            "M2T_MMDC_BIN" => Some(OsString::new()),
            "HANDOFF_MMDC_BIN" => Some(OsString::from("/old/mmdc")),
            _ => None,
        };
        assert_eq!(
            env_override_with(Tool::Mmdc.spec(), get),
            Some(OsString::from("/old/mmdc"))
        );
    }

    #[test]
    fn env_override_is_none_when_neither_variable_is_set() {
        assert_eq!(env_override_with(Tool::Mmdc.spec(), |_| None), None);
    }

    #[test]
    fn mmdc_error_carries_npm_install_command() {
        let msg = DepError {
            tool: Tool::Mmdc,
            status: ToolStatus::NotFound,
        }
        .to_string();
        assert!(
            msg.contains("npm install -g @mermaid-js/mermaid-cli"),
            "{msg}"
        );
    }

    #[test]
    fn too_old_error_shows_found_and_required_versions() {
        let msg = DepError {
            tool: Tool::Typst,
            status: ToolStatus::TooOld {
                path: PathBuf::from("/usr/bin/typst"),
                version: Version::new(0, 9, 0),
                min: Version::new(0, 12, 0),
            },
        }
        .to_string();
        assert!(msg.contains("0.9.0"), "{msg}");
        assert!(msg.contains("0.12.0"), "{msg}");
        assert!(msg.contains("/usr/bin/typst"), "{msg}");
        assert!(msg.contains("Install / upgrade"), "{msg}");
    }

    #[test]
    fn into_result_maps_statuses() {
        let found = ToolStatus::Found {
            path: PathBuf::from("/x/typst"),
            version: Some(Version::new(0, 13, 0)),
        };
        assert_eq!(
            into_result(Tool::Typst, found).unwrap().path,
            PathBuf::from("/x/typst")
        );
        let err = into_result(Tool::Typst, ToolStatus::NotFound).unwrap_err();
        assert_eq!(err.status, ToolStatus::NotFound);
    }

    #[test]
    fn find_in_path_returns_none_for_empty_path() {
        assert_eq!(find_in_path(&["typst"], OsStr::new("")), None);
    }

    #[cfg(unix)]
    mod unix {
        use super::*;
        use std::os::unix::fs::PermissionsExt;

        /// `execve` fails with ETXTBSY (os error 26) while any process still holds
        /// the file open for writing. Closing our own fd is not enough: a sibling
        /// test thread may `fork()` between `create` and `close`, and the child
        /// keeps a copy of the write fd until it reaches its own `exec`.
        const ETXTBSY: i32 = 26;
        const EXEC_READY_ATTEMPTS: u32 = 200;

        fn fake_tool(dir: &Path, name: &str, script_body: &str) -> PathBuf {
            let p = dir.join(name);
            {
                let mut f = std::fs::File::create(&p).unwrap();
                std::io::Write::write_all(&mut f, format!("#!/bin/sh\n{script_body}\n").as_bytes())
                    .unwrap();
                f.sync_all().unwrap();
            }
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            // Wait until no forked child still holds the write fd, so later
            // executions of this tool cannot race. The scripts are side-effect free.
            for _ in 0..EXEC_READY_ATTEMPTS {
                match std::process::Command::new(&p).output() {
                    Err(e) if e.raw_os_error() == Some(ETXTBSY) => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    _ => return p,
                }
            }
            panic!("{} still busy (ETXTBSY) after waiting", p.display());
        }

        fn path_of(dir: &Path) -> OsString {
            dir.as_os_str().to_owned()
        }

        #[test]
        fn detects_tool_on_path_and_reads_version() {
            let dir = tempfile::tempdir().unwrap();
            let bin = fake_tool(dir.path(), "typst", "echo 'typst 0.13.1 (abc)'");
            let status = detect_in(Tool::Typst, &path_of(dir.path()), None);
            assert_eq!(
                status,
                ToolStatus::Found {
                    path: bin,
                    version: Some(Version::new(0, 13, 1))
                }
            );
        }

        #[test]
        fn missing_tool_is_not_found() {
            let dir = tempfile::tempdir().unwrap();
            assert_eq!(
                detect_in(Tool::Typst, &path_of(dir.path()), None),
                ToolStatus::NotFound
            );
        }

        #[test]
        fn old_version_is_too_old() {
            let dir = tempfile::tempdir().unwrap();
            let bin = fake_tool(dir.path(), "typst", "echo 'typst 0.9.0'");
            assert_eq!(
                detect_in(Tool::Typst, &path_of(dir.path()), None),
                ToolStatus::TooOld {
                    path: bin,
                    version: Version::new(0, 9, 0),
                    min: Version::new(0, 12, 0)
                }
            );
        }

        #[test]
        fn minimum_version_itself_is_accepted() {
            let dir = tempfile::tempdir().unwrap();
            fake_tool(dir.path(), "typst", "echo 'typst 0.12.0'");
            assert!(matches!(
                detect_in(Tool::Typst, &path_of(dir.path()), None),
                ToolStatus::Found { .. }
            ));
        }

        #[test]
        fn unparsable_version_is_accepted_without_a_version() {
            let dir = tempfile::tempdir().unwrap();
            fake_tool(dir.path(), "typst", "echo 'dev build'");
            assert!(matches!(
                detect_in(Tool::Typst, &path_of(dir.path()), None),
                ToolStatus::Found { version: None, .. }
            ));
        }

        #[test]
        fn failing_version_command_is_unusable() {
            let dir = tempfile::tempdir().unwrap();
            fake_tool(dir.path(), "typst", "exit 3");
            assert!(matches!(
                detect_in(Tool::Typst, &path_of(dir.path()), None),
                ToolStatus::Unusable { .. }
            ));
        }

        #[test]
        fn version_on_stderr_is_read() {
            let dir = tempfile::tempdir().unwrap();
            fake_tool(dir.path(), "mmdc", "echo '11.4.2' >&2");
            assert!(matches!(
                detect_in(Tool::Mmdc, &path_of(dir.path()), None),
                ToolStatus::Found { version: Some(v), .. } if v == Version::new(11, 4, 2)
            ));
        }

        #[test]
        fn non_executable_file_is_not_found() {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("typst"), "#!/bin/sh\necho 'typst 0.13.0'\n").unwrap();
            assert_eq!(
                detect_in(Tool::Typst, &path_of(dir.path()), None),
                ToolStatus::NotFound
            );
        }

        #[test]
        fn override_path_wins_over_path_search() {
            let on_path = tempfile::tempdir().unwrap();
            let pinned = tempfile::tempdir().unwrap();
            fake_tool(on_path.path(), "typst", "echo 'typst 0.12.0'");
            let pinned_bin = fake_tool(pinned.path(), "my-typst", "echo 'typst 0.14.0'");
            let status = detect_in(
                Tool::Typst,
                &path_of(on_path.path()),
                Some(pinned_bin.as_os_str()),
            );
            assert_eq!(
                status,
                ToolStatus::Found {
                    path: pinned_bin,
                    version: Some(Version::new(0, 14, 0))
                }
            );
        }

        #[test]
        fn override_pointing_at_missing_file_is_unusable_and_names_the_variable() {
            let dir = tempfile::tempdir().unwrap();
            let status = detect_in(
                Tool::Typst,
                &path_of(dir.path()),
                Some(dir.path().join("nope").as_os_str()),
            );
            match status {
                ToolStatus::Unusable { reason, .. } => {
                    assert!(reason.contains("M2T_TYPST_BIN"), "{reason}")
                }
                other => panic!("expected Unusable, got {other:?}"),
            }
        }

        #[test]
        fn bare_name_override_is_resolved_on_path() {
            let dir = tempfile::tempdir().unwrap();
            let bin = fake_tool(dir.path(), "typst-nightly", "echo 'typst 0.15.0'");
            let status = detect_in(
                Tool::Typst,
                &path_of(dir.path()),
                Some(OsStr::new("typst-nightly")),
            );
            assert!(matches!(status, ToolStatus::Found { path, .. } if path == bin));
        }

        #[test]
        fn dot_slash_override_is_a_path_not_a_bare_name() {
            let on_path = tempfile::tempdir().unwrap();
            fake_tool(on_path.path(), "typst", "echo 'typst 0.13.0'");
            let status = detect_in(
                Tool::Typst,
                &path_of(on_path.path()),
                Some(OsStr::new("./definitely-not-here/typst")),
            );
            assert!(matches!(status, ToolStatus::Unusable { .. }), "{status:?}");
        }

        #[test]
        fn empty_override_is_ignored() {
            let dir = tempfile::tempdir().unwrap();
            fake_tool(dir.path(), "typst", "echo 'typst 0.13.0'");
            assert!(matches!(
                detect_in(Tool::Typst, &path_of(dir.path()), Some(OsStr::new(""))),
                ToolStatus::Found { .. }
            ));
        }

        #[test]
        fn chrome_prefers_headless_shell_over_full_chrome() {
            let dir = tempfile::tempdir().unwrap();
            fake_tool(
                dir.path(),
                "google-chrome",
                "echo 'Google Chrome 150.0.1.2'",
            );
            let shell = fake_tool(
                dir.path(),
                "chrome-headless-shell",
                "echo 'HeadlessChrome 131.0.1.2'",
            );
            let status = detect_in(Tool::ChromeHeadlessShell, &path_of(dir.path()), None);
            assert!(matches!(status, ToolStatus::Found { path, .. } if path == shell));
        }
    }
    #[cfg(feature = "bundled-typst")]
    mod bundled {
        use super::*;

        #[test]
        fn typst_is_found_without_a_cli_and_reports_the_embedded_version() {
            // `detect` ignores PATH and M2T_TYPST_BIN: the compiler is
            // part of the binary.
            match detect(Tool::Typst) {
                ToolStatus::Found { path, version } => {
                    assert_eq!(path, PathBuf::from(BUNDLED_TYPST_PATH));
                    let version = version.expect("embedded version");
                    assert!(version >= Tool::Typst.spec().min_version.unwrap());
                }
                other => panic!("expected the bundled compiler, got {other:?}"),
            }
            assert!(require(Tool::Typst).is_ok());
        }

        #[test]
        fn a_set_typst_bin_earns_a_deprecation_notice_naming_the_variable() {
            let msg = typst_bin_deprecation(Some(OsStr::new("/opt/typst"))).expect("notice");
            assert!(msg.contains("M2T_TYPST_BIN"), "{msg}");
            assert!(msg.contains("/opt/typst"), "{msg}");
            assert!(msg.contains("deprecated"), "{msg}");
        }

        #[test]
        fn an_unset_or_empty_typst_bin_earns_no_notice() {
            assert_eq!(typst_bin_deprecation(None), None);
            assert_eq!(typst_bin_deprecation(Some(OsStr::new(""))), None);
        }
    }
}
