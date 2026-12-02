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

// ---------------------------------------------------------------------------
// Writing: change top-level keys in place, keeping comments and layout.
// ---------------------------------------------------------------------------

use std::collections::HashMap;

use toml_edit::{DocumentMut, Item};

use crate::schema::Schema;
use crate::value::Value;

/// Load a levers file for editing.
pub fn load_edit(path: &Path) -> Result<DocumentMut, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    text.parse::<DocumentMut>()
        .map_err(|e| e.to_string().trim_end().to_string())
}

pub fn save(doc: &DocumentMut, path: &Path) -> Result<(), String> {
    fs::write(path, doc.to_string()).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

pub fn edit_value(v: &Value) -> toml_edit::Value {
    match v {
        Value::Int(i) => (*i).into(),
        Value::Text(s) => s.as_str().into(),
    }
}

/// Where a key the file doesn't have yet goes.
pub enum Placement<'a> {
    /// After the last lever that comes before it in schema order. With none,
    /// just above the file's first lever, taking over that lever's leading
    /// comments (its section header); with no levers at all, at the end.
    SchemaOrder(&'a Schema),
    /// First in the file (the `mode` key).
    Top,
}

/// Set top-level `key` to `value`. An existing key keeps its comments and
/// position; a new one goes where `placement` says. Plain keys always render
/// above the file's tables.
pub fn set_top_level(
    doc: &mut DocumentMut,
    key: &str,
    value: toml_edit::Value,
    placement: Placement,
) {
    let root = doc.as_table_mut();
    if let Some(Item::Value(old)) = root.get_mut(key) {
        let decor = old.decor().clone();
        *old = value;
        *old.decor_mut() = decor;
        return;
    }
    root.remove(key);

    // Plain keys in file order; tables keep their own positions.
    let order: Vec<String> = root
        .iter()
        .filter(|(_, item)| item.is_value())
        .map(|(k, _)| k.to_string())
        .collect();
    let index = match placement {
        Placement::Top => 0,
        Placement::SchemaOrder(schema) => {
            let rank = schema.levers.get_index_of(key);
            let before = |k: &str| match (schema.levers.get_index_of(k), rank) {
                (Some(i), Some(r)) => i < r,
                _ => false,
            };
            match order.iter().rposition(|k| before(k)) {
                Some(i) => i + 1,
                None => match order.iter().position(|k| schema.levers.contains_key(k)) {
                    Some(first) => {
                        // Take over the first lever's leading comments.
                        let mut first_key = root.key_mut(&order[first]).expect("listed above");
                        let prefix = first_key.leaf_decor().prefix().cloned();
                        first_key.leaf_decor_mut().set_prefix("");
                        root.insert(key, Item::Value(value));
                        if let Some(prefix) = prefix {
                            root.key_mut(key)
                                .expect("just inserted")
                                .leaf_decor_mut()
                                .set_prefix(prefix);
                        }
                        reorder(root, &order, key, first);
                        return;
                    }
                    None => order.len(),
                },
            }
        }
    };
    root.insert(key, Item::Value(value));
    reorder(root, &order, key, index);
}

/// Sort the table's plain keys into `order` with `new_key` at `index`.
fn reorder(root: &mut toml_edit::Table, order: &[String], new_key: &str, index: usize) {
    let mut ranks: HashMap<String, usize> = HashMap::new();
    for (i, k) in order.iter().enumerate() {
        ranks.insert(k.clone(), if i < index { i } else { i + 1 });
    }
    ranks.insert(new_key.to_string(), index);
    // Tables sort after every plain key; their display order comes from their positions.
    root.sort_values_by(|k1, _, k2, _| {
        let r = |k: &toml_edit::Key| ranks.get(k.get()).copied().unwrap_or(usize::MAX);
        r(k1).cmp(&r(k2))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\
# header comment

# Active mode
mode = \"\"

# --- Project context ---
lifecycle_stage = \"pre_launch\" # trailing
team_mode = \"solo\"

# --- Automation ---
ci_gate = \"none\"

[modes.prototype]
label = \"Prototype\"

[modes.prototype.overrides]
ci_gate = \"none\"
";

    fn set(text: &str, key: &str, value: toml_edit::Value, placement: Placement) -> String {
        let mut doc: DocumentMut = text.parse().unwrap();
        set_top_level(&mut doc, key, value, placement);
        doc.to_string()
    }

    #[test]
    fn changes_a_value_in_place_keeping_comments() {
        let out = set(
            FILE,
            "lifecycle_stage",
            "mature".into(),
            Placement::SchemaOrder(Schema::get()),
        );
        assert_eq!(
            out,
            FILE.replace("\"pre_launch\" # trailing", "\"mature\" # trailing")
        );
    }

    #[test]
    fn a_number_replaces_text() {
        let out = set(
            FILE,
            "ci_gate",
            2.into(),
            Placement::SchemaOrder(Schema::get()),
        );
        assert!(out.contains("\nci_gate = 2\n\n[modes.prototype]"), "{out}");
    }

    #[test]
    fn a_new_key_goes_after_its_schema_predecessor() {
        // settle_up sits between team_mode and ci_gate in the schema.
        let out = set(
            FILE,
            "settle_up",
            "gate".into(),
            Placement::SchemaOrder(Schema::get()),
        );
        let expected = FILE.replace(
            "team_mode = \"solo\"\n",
            "team_mode = \"solo\"\nsettle_up = \"gate\"\n",
        );
        assert_eq!(out, expected);
    }

    #[test]
    fn a_new_last_key_stays_above_the_tables() {
        let out = set(
            FILE,
            "doc_sync",
            "apply".into(),
            Placement::SchemaOrder(Schema::get()),
        );
        let expected = FILE.replace(
            "ci_gate = \"none\"\n\n[modes",
            "ci_gate = \"none\"\ndoc_sync = \"apply\"\n\n[modes",
        );
        assert_eq!(out, expected);
    }

    #[test]
    fn a_new_first_lever_takes_the_section_header() {
        let text = FILE.replace("lifecycle_stage = \"pre_launch\" # trailing\n", "");
        let out = set(
            &text,
            "lifecycle_stage",
            "mature".into(),
            Placement::SchemaOrder(Schema::get()),
        );
        assert!(
            out.contains("mode = \"\"\n\n# --- Project context ---\nlifecycle_stage = \"mature\"\nteam_mode = \"solo\"\n"),
            "{out}"
        );
    }

    #[test]
    fn a_new_key_in_a_file_without_levers_goes_last() {
        let out = set(
            "# just a comment\nmode = \"\"\n",
            "ci_gate",
            "none".into(),
            Placement::SchemaOrder(Schema::get()),
        );
        assert_eq!(out, "# just a comment\nmode = \"\"\nci_gate = \"none\"\n");
    }

    #[test]
    fn mode_goes_first() {
        let text = "ci_gate = \"none\"\n";
        assert_eq!(
            set(text, "mode", "prototype".into(), Placement::Top),
            "mode = \"prototype\"\nci_gate = \"none\"\n"
        );
    }

    #[test]
    fn an_empty_file() {
        assert_eq!(
            set(
                "",
                "ci_gate",
                "none".into(),
                Placement::SchemaOrder(Schema::get())
            ),
            "ci_gate = \"none\"\n"
        );
    }

    #[test]
    fn the_result_always_parses_back() {
        for key in [
            "lifecycle_stage",
            "settle_up",
            "doc_sync",
            "mode",
            "repo_layout",
        ] {
            let out = set(FILE, key, "x".into(), Placement::SchemaOrder(Schema::get()));
            let parsed: toml::Table = out.parse().unwrap_or_else(|e| panic!("{key}: {e}\n{out}"));
            assert_eq!(parsed[key].as_str(), Some("x"));
            assert!(parsed["modes"]["prototype"]["overrides"].is_table());
        }
    }
}
