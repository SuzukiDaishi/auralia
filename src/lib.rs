#![deny(unsafe_op_in_unsafe_fn)]
//! Auralia v0.4.4 Cargo/Editor/Bank-boundary reference implementation.
//!
//! The crate intentionally keeps the device backend outside the runtime. Hosts
//! submit bounded commands and pull channel-bed audio with `Runtime::render`.

pub mod artifact;
pub mod asd1;
pub mod attenuation;
#[cfg(feature = "authoring")]
pub mod authoring_fs;
pub mod bank;
#[cfg(feature = "authoring")]
pub mod bindings;
pub mod capture;
#[cfg(feature = "authoring")]
pub mod compiler;
#[cfg(feature = "authoring")]
pub mod editor;
#[cfg(feature = "authoring")]
pub mod editor_contract;
#[cfg(feature = "authoring")]
pub mod editor_host;
#[cfg(feature = "authoring")]
pub mod editor_preview;
#[cfg(feature = "authoring")]
pub mod editor_revision;
#[cfg(feature = "authoring")]
pub mod editor_session;
#[cfg(feature = "authoring")]
pub mod editor_undo;
pub mod error;
pub mod ffi;
pub mod ids;
pub mod io;
pub mod ir;
pub mod live;
#[cfg(feature = "authoring")]
pub mod lsp;
pub mod midi;
#[cfg(feature = "authoring")]
pub mod migration;
pub mod player;
#[cfg(feature = "authoring")]
pub mod project;
pub mod property;
pub mod query;
pub mod random;
pub mod runtime;
pub mod runtime_bank;
#[cfg(feature = "authoring")]
pub mod scaffold;
#[cfg(feature = "authoring")]
pub mod semantic;
#[cfg(feature = "authoring")]
pub mod source_provider;
#[cfg(feature = "authoring")]
pub mod symbols;
#[cfg(feature = "authoring")]
pub mod syntax;
pub mod time;
#[cfg(feature = "authoring")]
pub mod toolchain;
pub mod wasm;
#[cfg(feature = "authoring")]
pub mod webclap;
pub mod webclap_runtime;

pub use error::{AuraliaError, AuraliaResult, Diagnostic, DiagnosticClass, Severity};
pub use ids::{AuthoringId, ProjectNamespaceId, ResourceId, RuntimeHandle};
pub use runtime::{OutputLayout, Runtime, RuntimeConfig};

pub const SOURCE_LANGUAGE_VERSION: &str = "0.4";
pub const RUNTIME_ABI_VERSION: u32 = 1;
pub const BANK_FORMAT_MAJOR: u16 = 1;
pub const BANK_FORMAT_MINOR: u16 = 0;
pub const STRUCTURED_DATA_VERSION: u32 = 1;
