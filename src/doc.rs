//! Reading levers files.

use std::fs;
use std::path::Path;

/// A levers file's contents, keys in file order.
pub type Table = toml::Table;

/// Load a levers file. `Err` carries the read or parse error.
pub fn load(path: &Path) -> Result<Table, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    text.parse::<Table>()
        .map_err(|e| e.to_string().trim_end().to_string())
}

/// The active mode a file names: `mode = ""` or no `mode` key means none.
pub fn active_mode(data: &Table) -> Option<&str> {
    data.get("mode")
        .and_then(toml::Value::as_str)
        .filter(|s| !s.is_empty())
}

/// The `[modes]` table, or an empty one when it is missing or not a table.
pub fn modes(data: &Table) -> Table {
    data.get("modes")
        .and_then(toml::Value::as_table)
        .cloned()
        .unwrap_or_default()
}
