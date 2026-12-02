//! The editor's state and the pure logic that moves it. No terminal here.

use indexmap::IndexMap;

use crate::doc::{self, Table};
use crate::schema::{Role, Schema};
use crate::value::Value;

/// How the "no mode" choice shows in the mode strip.
pub const NO_MODE: &str = "(none)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter,
    /// Esc, q, or Ctrl-C.
    Cancel,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// The mode strip (root and single files with modes).
    Mode,
    /// A category heading.
    Header(String),
    /// One lever.
    Row(String),
}

impl Entry {
    fn selectable(&self) -> bool {
        !matches!(self, Entry::Header(_))
    }
}

/// A key the editor changed: (key, old value, new value). For `mode`, `None`
/// is no mode.
pub type Change = (String, Option<Value>, Option<Value>);

pub struct State {
    pub title: String,
    pub entries: Vec<Entry>,
    pub selected: usize,
    /// Each lever's value as the editor has it now.
    pub current: IndexMap<String, Option<Value>>,
    /// Each lever's value when the editor opened.
    pub initial: IndexMap<String, Option<Value>>,
    pub modes: Table,
    /// `None` first (no mode), then each defined mode.
    pub mode_values: Vec<Option<String>>,
    pub mode_initial: Option<String>,
    pub mode_current: Option<String>,
}

/// What a key press does to the session.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Continue,
    /// Only redraw when something moved.
    Redraw,
    Save,
    Cancel,
}

impl State {
    pub fn new(title: String, schema: &Schema, role: Role, data: &Table) -> State {
        let modes = doc::modes(data);
        let mode_row = !modes.is_empty() && role != Role::Package;
        let mut entries = Vec::new();
        if mode_row {
            entries.push(Entry::Mode);
        }
        for (cat_id, cat) in &schema.categories {
            let keys: Vec<&String> = schema
                .levers
                .iter()
                .filter(|(_, l)| &l.category == cat_id && role.allowed_scopes().contains(&l.scope))
                .map(|(k, _)| k)
                .collect();
            if keys.is_empty() {
                continue;
            }
            entries.push(Entry::Header(cat.label.clone()));
            entries.extend(keys.into_iter().map(|k| Entry::Row(k.clone())));
        }

        let initial: IndexMap<String, Option<Value>> = entries
            .iter()
            .filter_map(|e| match e {
                Entry::Row(k) => Some((k.clone(), data.get(k).and_then(Value::from_toml))),
                _ => None,
            })
            .collect();
        // A stale `mode` naming no defined mode drops out, so it can be re-picked.
        let mode_initial = doc::active_mode(data)
            .filter(|m| mode_row && modes.contains_key(*m))
            .map(String::from);
        let mode_values = if mode_row {
            std::iter::once(None)
                .chain(modes.keys().map(|m| Some(m.clone())))
                .collect()
        } else {
            Vec::new()
        };
        let selected = entries.iter().position(Entry::selectable).unwrap_or(0);
        State {
            title,
            entries,
            selected,
            current: initial.clone(),
            initial,
            modes,
            mode_values,
            mode_current: mode_initial.clone(),
            mode_initial,
        }
    }

    pub fn has_rows(&self) -> bool {
        self.entries.iter().any(Entry::selectable)
    }

    pub fn enabled(&self, key: &str, schema: &Schema) -> Result<(), String> {
        schema.is_enabled(key, |dep| self.current.get(dep).cloned().flatten())
    }

    /// The overrides of the mode now chosen.
    pub fn overlay(&self) -> Table {
        self.mode_current
            .as_deref()
            .and_then(|m| self.modes.get(m))
            .and_then(toml::Value::as_table)
            .and_then(|d| d.get("overrides"))
            .and_then(toml::Value::as_table)
            .cloned()
            .unwrap_or_default()
    }

    pub fn handle(&mut self, key: Key, schema: &Schema) -> Outcome {
        match key {
            Key::Cancel => Outcome::Cancel,
            Key::Enter => Outcome::Save,
            Key::Up => {
                self.selected = next_row(&self.entries, self.selected, -1);
                Outcome::Redraw
            }
            Key::Down => {
                self.selected = next_row(&self.entries, self.selected, 1);
                Outcome::Redraw
            }
            Key::Left | Key::Right => {
                let direction = if key == Key::Left { -1 } else { 1 };
                match self.entries.get(self.selected).cloned() {
                    Some(Entry::Mode) if !self.mode_values.is_empty() => {
                        let i = self
                            .mode_values
                            .iter()
                            .position(|m| *m == self.mode_current)
                            .unwrap_or(0);
                        self.mode_current =
                            self.mode_values[wrap(i, direction, self.mode_values.len())].clone();
                    }
                    Some(Entry::Row(k)) if self.enabled(&k, schema).is_ok() => {
                        let values = &schema.levers[&k].values;
                        let next = advance(values, self.current[&k].as_ref(), direction);
                        self.current.insert(k, Some(next));
                    }
                    _ => {}
                }
                Outcome::Redraw
            }
            Key::Other => Outcome::Continue,
        }
    }

    /// What saving would change, the mode first.
    pub fn changes(&self) -> Vec<Change> {
        let mut out = Vec::new();
        if !self.mode_values.is_empty() && self.mode_current != self.mode_initial {
            out.push((
                "mode".to_string(),
                self.mode_initial.clone().map(Value::Text),
                self.mode_current.clone().map(Value::Text),
            ));
        }
        for (k, v) in &self.current {
            let Some(v) = v else { continue };
            let old = self.initial.get(k).cloned().flatten();
            if old.as_ref() != Some(v) {
                out.push((k.clone(), old, Some(v.clone())));
            }
        }
        out
    }
}

fn wrap(i: usize, direction: isize, n: usize) -> usize {
    (i as isize + direction).rem_euclid(n as isize) as usize
}

/// Cycle through `values` from `current`, wrapping. A value that isn't in the
/// enum (unset or invalid) steps onto the first.
pub fn advance(values: &[Value], current: Option<&Value>, direction: isize) -> Value {
    match current.and_then(|c| values.iter().position(|v| v == c)) {
        Some(i) => values[wrap(i, direction, values.len())].clone(),
        None => values[0].clone(),
    }
}

/// The next selectable entry from `idx` in `direction`, skipping headers and
/// wrapping around.
pub fn next_row(entries: &[Entry], idx: usize, direction: isize) -> usize {
    let n = entries.len();
    let mut i = idx;
    for _ in 0..n {
        i = wrap(i, direction, n);
        if entries[i].selectable() {
            return i;
        }
    }
    idx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(role: Role) -> Table {
        crate::cmd::init::template(role).parse().unwrap()
    }

    fn state(role: Role) -> State {
        State::new("t".into(), Schema::get(), role, &template(role))
    }

    fn select(s: &mut State, key: &str) {
        s.selected = s
            .entries
            .iter()
            .position(|e| *e == Entry::Row(key.into()))
            .unwrap();
    }

    #[test]
    fn advance_wraps_and_recovers() {
        let v = vec![
            Value::Text("a".into()),
            Value::Int(1),
            Value::Text("b".into()),
        ];
        assert_eq!(
            advance(&v, Some(&Value::Int(1)), 1),
            Value::Text("b".into())
        );
        assert_eq!(
            advance(&v, Some(&Value::Text("b".into())), 1),
            Value::Text("a".into())
        );
        assert_eq!(
            advance(&v, Some(&Value::Text("a".into())), -1),
            Value::Text("b".into())
        );
        assert_eq!(advance(&v, None, 1), Value::Text("a".into()));
        assert_eq!(
            advance(&v, Some(&Value::Text("zzz".into())), -1),
            Value::Text("a".into())
        );
    }

    #[test]
    fn rows_follow_the_role() {
        let single = state(Role::Single);
        assert_eq!(single.entries[0], Entry::Mode);
        assert!(
            single
                .entries
                .contains(&Entry::Row("lifecycle_stage".into()))
        );
        let pkg = state(Role::Package);
        assert!(!pkg.entries.contains(&Entry::Mode));
        assert!(!pkg.entries.contains(&Entry::Row("team_mode".into())));
        assert!(pkg.entries.contains(&Entry::Row("lifecycle_stage".into())));
    }

    #[test]
    fn up_and_down_skip_headers_and_wrap() {
        let mut s = state(Role::Single);
        assert_eq!(s.selected, 0); // the mode row
        s.handle(Key::Down, Schema::get());
        assert!(matches!(&s.entries[s.selected], Entry::Row(_)));
        s.handle(Key::Up, Schema::get());
        assert_eq!(s.selected, 0);
        s.handle(Key::Up, Schema::get());
        assert_eq!(s.entries[s.selected], Entry::Row("doc_sync".into()));
    }

    #[test]
    fn changing_values_and_mode_are_reported() {
        let mut s = state(Role::Single);
        s.handle(Key::Right, Schema::get()); // mode: (none) → prototype
        select(&mut s, "ci_gate");
        s.handle(Key::Right, Schema::get()); // none → advisory
        let changes = s.changes();
        assert_eq!(
            changes[0],
            ("mode".into(), None, Some(Value::Text("prototype".into())))
        );
        assert_eq!(
            changes[1],
            (
                "ci_gate".into(),
                Some(Value::Text("none".into())),
                Some(Value::Text("advisory".into()))
            )
        );
        assert_eq!(changes.len(), 2);
        assert_eq!(s.overlay()["ci_gate"].as_str(), Some("none"));
    }

    #[test]
    fn a_gated_off_lever_does_not_move() {
        let mut s = state(Role::Single);
        select(&mut s, "ci_retry"); // ci_gate = none disables it
        assert!(s.enabled("ci_retry", Schema::get()).is_err());
        s.handle(Key::Right, Schema::get());
        assert!(s.changes().is_empty());
    }

    #[test]
    fn unset_levers_stay_unchanged_until_touched() {
        let mut s = state(Role::Single);
        assert_eq!(s.current["settle_up"], None);
        assert!(s.changes().is_empty());
        select(&mut s, "settle_up");
        s.handle(Key::Right, Schema::get());
        assert_eq!(
            s.changes(),
            vec![("settle_up".into(), None, Some(Value::Text("none".into())))]
        );
    }

    #[test]
    fn enter_saves_and_cancel_cancels() {
        let mut s = state(Role::Root);
        assert_eq!(s.handle(Key::Enter, Schema::get()), Outcome::Save);
        assert_eq!(s.handle(Key::Cancel, Schema::get()), Outcome::Cancel);
        assert_eq!(s.handle(Key::Other, Schema::get()), Outcome::Continue);
    }
}
