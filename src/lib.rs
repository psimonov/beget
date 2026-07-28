#![allow(clippy::missing_errors_doc)]

pub mod api;
pub mod credentials;
pub mod error;
pub mod model;
pub mod state;
pub mod update;

pub use error::{AppError, ExitCode};

pub const USER_AGENT: &str = concat!("beget/", env!("CARGO_PKG_VERSION"));
