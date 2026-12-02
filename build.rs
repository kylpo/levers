//! Fail the build when the built-in schema doesn't parse or is inconsistent.

#[allow(dead_code)]
#[path = "src/value.rs"]
mod value;

#[allow(dead_code)]
#[path = "src/schema.rs"]
mod schema;

fn main() {
    for path in ["schema.toml", "src/schema.rs", "src/value.rs"] {
        println!("cargo::rerun-if-changed={path}");
    }
    let schema = match schema::Schema::parse(schema::SCHEMA_TOML) {
        Ok(s) => s,
        Err(e) => panic!("schema.toml does not parse:\n{e}"),
    };
    let problems = schema.problems();
    if !problems.is_empty() {
        panic!("schema.toml is inconsistent:\n  {}", problems.join("\n  "));
    }
}
