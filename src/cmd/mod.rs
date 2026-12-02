//! One module per command. Each returns the process exit code.

pub mod audit;
pub mod detect;
pub mod get;
pub mod init;
pub mod list_enums;
pub mod mode;
pub mod set;
pub mod validate;

use std::process::ExitCode;

/// Print `error: <msg>` to stderr and return `code`.
pub fn die(msg: impl std::fmt::Display, code: u8) -> ExitCode {
    eprintln!("error: {msg}");
    ExitCode::from(code)
}
