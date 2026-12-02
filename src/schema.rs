//! The lever schema, built into the binary from `schema.toml`.
//!
//! `build.rs` includes this file too, to reject an inconsistent schema at
//! build time, so it depends only on `crate::value` and outside crates.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use indexmap::IndexMap;
use serde::Deserialize;

use crate::value::Value;

pub const SCHEMA_TOML: &str = include_str!("../schema.toml");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Repo,
    Package,
    Either,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Repo => "repo",
            Scope::Package => "package",
            Scope::Either => "either",
        }
    }
}

/// The shape of a levers file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A single-repo project: one file declares everything.
    Single,
    /// A monorepo's root file: repo-scoped keys.
    Root,
    /// A monorepo package file: package-scoped keys.
    Package,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Single => "single",
            Role::Root => "root",
            Role::Package => "package",
        }
    }

    /// Scopes whose keys a file of this role may declare.
    pub fn allowed_scopes(self) -> &'static [Scope] {
        match self {
            Role::Single => &[Scope::Repo, Scope::Package, Scope::Either],
            Role::Root => &[Scope::Repo, Scope::Either],
            Role::Package => &[Scope::Package, Scope::Either],
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModeSchema {
    pub required: Vec<String>,
    pub optional: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Category {
    pub label: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DependsOn {
    pub key: String,
    pub enabled_when: Vec<Value>,
    pub disabled_default: Value,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lever {
    pub scope: Scope,
    pub category: String,
    /// A soft-read knob: never required in a file.
    #[serde(default)]
    pub optional: bool,
    pub values: Vec<Value>,
    /// Values strictest → loosest, for `merge-strictest`.
    pub strictness: Option<Vec<Value>>,
    pub depends_on: Option<DependsOn>,
    pub description: Option<String>,
    /// Keyed by the value's text form (`"1"` for the number 1).
    #[serde(default)]
    pub value_descriptions: IndexMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schema {
    pub mode_schema: ModeSchema,
    pub categories: IndexMap<String, Category>,
    pub levers: IndexMap<String, Lever>,
    /// lifecycle_stage → {lever → default}.
    #[serde(default)]
    pub stage_profiles: IndexMap<String, IndexMap<String, Value>>,
}

impl Schema {
    pub fn parse(text: &str) -> Result<Schema, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    /// The schema built into this binary. `build.rs` has already checked it.
    pub fn get() -> &'static Schema {
        static SCHEMA: OnceLock<Schema> = OnceLock::new();
        SCHEMA.get_or_init(|| Schema::parse(SCHEMA_TOML).expect("schema.toml checked by build.rs"))
    }

    pub fn lever(&self, key: &str) -> Option<&Lever> {
        self.levers.get(key)
    }

    /// Levers whose default some lifecycle_stage supplies.
    pub fn stage_supplied_keys(&self) -> BTreeSet<&str> {
        self.stage_profiles
            .values()
            .flat_map(|p| p.keys().map(String::as_str))
            .collect()
    }

    /// Keys a file of this role must declare. Stage-supplied and optional
    /// levers are excluded: lifecycle_stage or the soft-read default supplies them.
    pub fn required_for(&self, role: Role) -> BTreeSet<&str> {
        let supplied = self.stage_supplied_keys();
        let scopes: &[Scope] = match role {
            Role::Single => &[Scope::Repo, Scope::Package],
            Role::Root => &[Scope::Repo],
            Role::Package => &[Scope::Package],
        };
        self.levers
            .iter()
            .filter(|(k, l)| {
                scopes.contains(&l.scope) && !l.optional && !supplied.contains(k.as_str())
            })
            .map(|(k, _)| k.as_str())
            .collect()
    }

    /// Keys a file of this role must not declare.
    pub fn forbidden_for(&self, role: Role) -> BTreeSet<&str> {
        let forbidden = match role {
            Role::Single => return BTreeSet::new(),
            Role::Root => Scope::Package,
            Role::Package => Scope::Repo,
        };
        self.levers
            .iter()
            .filter(|(_, l)| l.scope == forbidden)
            .map(|(k, _)| k.as_str())
            .collect()
    }

    /// Fields a `[modes.<name>]` entry may carry.
    pub fn mode_allowed_fields(&self) -> BTreeSet<&str> {
        self.mode_schema
            .required
            .iter()
            .chain(&self.mode_schema.optional)
            .map(String::as_str)
            .collect()
    }

    /// Whether `key`'s `depends_on` holds, given the value of the lever it
    /// depends on. `Err` is the reason it doesn't, for display.
    pub fn is_enabled(
        &self,
        key: &str,
        dep_value: impl Fn(&str) -> Option<Value>,
    ) -> Result<(), String> {
        let Some(dep) = self.lever(key).and_then(|l| l.depends_on.as_ref()) else {
            return Ok(());
        };
        if dep_value(&dep.key).is_some_and(|v| dep.enabled_when.contains(&v)) {
            return Ok(());
        }
        Err(match dep.enabled_when.as_slice() {
            [only] => format!("N/A while `{} != {only}`", dep.key),
            all => format!(
                "N/A while `{}` not in [{}]",
                dep.key,
                all.iter()
                    .map(Value::to_string)
                    .collect::<Vec<_>>()
                    .join(" | ")
            ),
        })
    }

    /// The description of one of a lever's values.
    pub fn value_description(&self, key: &str, value: &Value) -> Option<&str> {
        self.lever(key)?
            .value_descriptions
            .get(&value.to_string())
            .map(String::as_str)
    }

    /// Every inconsistency in the schema; empty when it is sound.
    #[allow(dead_code)] // called by build.rs and the tests, not the binary
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (key, lever) in &self.levers {
            if !self.categories.contains_key(&lever.category) {
                out.push(format!("{key}: unknown category {:?}", lever.category));
            }
            if lever.values.is_empty() {
                out.push(format!("{key}: no values"));
            }
            if let Some(strict) = &lever.strictness {
                let a: BTreeSet<String> = strict.iter().map(Value::to_string).collect();
                let b: BTreeSet<String> = lever.values.iter().map(Value::to_string).collect();
                if a != b || strict.len() != lever.values.len() {
                    out.push(format!(
                        "{key}: strictness must list exactly the lever's values"
                    ));
                }
            }
            if let Some(dep) = &lever.depends_on {
                match self.levers.get(&dep.key) {
                    None => out.push(format!("{key}: depends_on unknown key {:?}", dep.key)),
                    Some(target) => {
                        for v in &dep.enabled_when {
                            if !target.values.contains(v) {
                                out.push(format!(
                                    "{key}: enabled_when value {v} is not a value of {}",
                                    dep.key
                                ));
                            }
                        }
                    }
                }
                if !lever.values.contains(&dep.disabled_default) {
                    out.push(format!(
                        "{key}: disabled_default {} is not one of its values",
                        dep.disabled_default
                    ));
                }
            }
            for vk in lever.value_descriptions.keys() {
                if !lever.values.iter().any(|v| &v.to_string() == vk) {
                    out.push(format!(
                        "{key}: value_descriptions names unknown value {vk:?}"
                    ));
                }
            }
        }
        let stages = self.levers.get("lifecycle_stage");
        for (stage, profile) in &self.stage_profiles {
            if !stages.is_some_and(|l| l.values.contains(&Value::Text(stage.clone()))) {
                out.push(format!(
                    "stage_profiles.{stage}: not a lifecycle_stage value"
                ));
            }
            for (key, v) in profile {
                match self.levers.get(key) {
                    None => out.push(format!("stage_profiles.{stage}.{key}: unknown lever")),
                    Some(l) if !l.values.contains(v) => out.push(format!(
                        "stage_profiles.{stage}.{key}: {v} is not one of its values"
                    )),
                    _ => {}
                }
            }
        }
        if self.mode_schema.required.is_empty() {
            out.push("mode_schema.required is empty".into());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_schema_is_sound() {
        assert_eq!(Schema::get().problems(), Vec::<String>::new());
    }

    #[test]
    fn mixed_value_types_survive() {
        let ci_retry = Schema::get().lever("ci_retry").unwrap();
        assert_eq!(ci_retry.values[0], Value::Text("off".into()));
        assert_eq!(ci_retry.values[1], Value::Int(1));
        assert!(ci_retry.value_descriptions.contains_key("1"));
    }

    #[test]
    fn required_and_forbidden_by_role() {
        let s = Schema::get();
        let single = s.required_for(Role::Single);
        assert!(single.contains("team_mode") && single.contains("lifecycle_stage"));
        // stage-supplied and optional levers are never required
        for k in [
            "code_review",
            "settle_up",
            "req_graders",
            "polish_parity_retry",
        ] {
            assert!(!single.contains(k), "{k} should not be required");
        }
        assert!(!s.required_for(Role::Root).contains("lifecycle_stage"));
        assert!(s.forbidden_for(Role::Root).contains("lifecycle_stage"));
        assert!(s.forbidden_for(Role::Package).contains("team_mode"));
        assert!(s.forbidden_for(Role::Single).is_empty());
    }

    #[test]
    fn rejects_a_broken_schema() {
        let broken = SCHEMA_TOML.replacen(
            "strictness = [\"mature\", \"post_launch\", \"pre_launch\", \"prototype\"]",
            "strictness = [\"mature\", \"bogus\"]",
            1,
        );
        let problems = Schema::parse(&broken).unwrap().problems();
        assert!(
            problems
                .iter()
                .any(|p| p.starts_with("lifecycle_stage: strictness")),
            "{problems:?}"
        );
    }

    #[test]
    fn rejects_unknown_fields() {
        let broken = SCHEMA_TOML.replacen(
            "[levers.repo_layout]\n",
            "[levers.repo_layout]\ncolour = \"red\"\n",
            1,
        );
        assert!(Schema::parse(&broken).is_err());
    }
}
