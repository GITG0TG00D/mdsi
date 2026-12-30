#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod cli;
pub mod config;
pub mod domain;
pub mod error;
pub mod shell;
pub mod ui;
