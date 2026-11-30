#![doc = include_str!("../README.md")]
#![warn(missing_docs)]
#![forbid(unsafe_code)]

//! # Modules
//!
//! * [`convert`] turns a Markdown body into Typst markup.
//! * [`types`] holds the conversion result and warning types.
//! * [`template`], [`mermaid`], [`deps`] and [`bundle_layout`] are the
//!   building blocks of a PDF export pipeline.
//! * [`pipeline`] wires those building blocks into one call: Markdown (or a
//!   bundle of documents) in, PDF out.
//! * `bundled` (feature `bundled-typst`) compiles Typst in-process.

pub mod bundle_layout;
#[cfg(feature = "bundled-typst")]
pub mod bundled;
pub mod convert;
pub mod deps;
pub mod mermaid;
pub mod pipeline;
pub mod template;
#[cfg(all(test, unix))]
pub(crate) mod test_support;
pub mod types;
