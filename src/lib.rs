//! orient-check: a heuristic pre-print orientation checker for FDM 3D printing.
//!
//! The library part (everything except `web`) is pure Rust and runs on the host, which is
//! what the unit tests exercise. The browser front end lives in `web` and is compiled for wasm32 only.

pub mod analysis;
pub mod camera;
pub mod i18n;
pub mod import;
pub mod math;
pub mod mesh;
pub mod samples;
pub mod search;
pub mod stl;
pub mod thin;
pub mod threemf;
pub mod zip;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::start;
