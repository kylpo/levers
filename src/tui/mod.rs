//! The interactive editor behind `levers init` and `levers set` with no arguments.

use std::path::Path;
use std::process::ExitCode;

use crate::schema::{Role, Schema};

/// Edit an existing levers file interactively.
pub fn edit_file(_target: &Path, _schema: &Schema) -> ExitCode {
    crate::cmd::not_yet("set (interactive)")
}

/// Start a new levers file from the role's template, interactively.
pub fn init_file(_target: &Path, _role: Role, _schema: &Schema) -> ExitCode {
    crate::cmd::not_yet("init (interactive)")
}
