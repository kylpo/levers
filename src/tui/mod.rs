//! The interactive editor behind `levers init` and `levers set` with no
//! arguments: ↑/↓ select a row, ←/→ cycle its value, Enter saves, Esc/q cancels.

pub mod model;
pub mod render;

use std::io::{IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::{cursor, execute, terminal};

use crate::cmd::die;
use crate::cmd::validate::infer_role;
use crate::doc::{self, Placement, Table};
use crate::schema::{Role, Schema};
use crate::value::Value;
use model::{Change, Key, Outcome, State};

/// Edit an existing levers file interactively.
pub fn edit_file(target: &Path, schema: &Schema) -> ExitCode {
    let data = match doc::load(target) {
        Ok(d) => d,
        Err(e) => return die(format_args!("failed to parse {}: {e}", target.display()), 2),
    };
    let role = infer_role(&data, schema);
    let title = format!(
        "levers set — {}  (role={})",
        target.display(),
        role.as_str()
    );
    let Some(changes) = run_editor(title, schema, role, &data) else {
        eprintln!("cancelled: no changes written");
        return ExitCode::SUCCESS;
    };
    if changes.is_empty() {
        println!("ok: {} (no changes)", target.display());
        return ExitCode::SUCCESS;
    }
    let mut edit = match doc::load_edit(target) {
        Ok(d) => d,
        Err(e) => return die(format_args!("failed to parse {}: {e}", target.display()), 2),
    };
    apply(&mut edit, &changes, schema);
    if let Err(e) = doc::save(&edit, target) {
        return die(e, 2);
    }
    let n = changes.len();
    let plural = if n == 1 { "" } else { "s" };
    print_summary(
        &format!("ok: {} — {n} change{plural}", target.display()),
        &changes,
    );
    ExitCode::SUCCESS
}

/// Start a new levers file from the role's template, interactively.
pub fn init_file(target: &Path, role: Role, schema: &Schema) -> ExitCode {
    let text = crate::cmd::init::template(role);
    let data: Table = text.parse().expect("built-in template parses");
    let title = format!(
        "levers init — {}  (role={})",
        target.display(),
        role.as_str()
    );
    let Some(changes) = run_editor(title, schema, role, &data) else {
        eprintln!("cancelled: no changes written");
        return ExitCode::SUCCESS;
    };
    if changes.is_empty() {
        return crate::cmd::init::write(target, text, role);
    }
    let mut edit: toml_edit::DocumentMut = text.parse().expect("built-in template parses");
    apply(&mut edit, &changes, schema);
    if let Err(code) = crate::cmd::init::write_file(target, &edit.to_string()) {
        return code;
    }
    let n = changes.len();
    let plural = if n == 1 { "" } else { "s" };
    print_summary(
        &format!(
            "ok: wrote {} (role={}, {n} tweak{plural} from template)",
            target.display(),
            role.as_str()
        ),
        &changes,
    );
    ExitCode::SUCCESS
}

fn apply(edit: &mut toml_edit::DocumentMut, changes: &[Change], schema: &Schema) {
    for (key, _, new) in changes {
        if key == "mode" {
            let value = match new {
                Some(v) => v.to_string(),
                None => String::new(),
            };
            doc::set_top_level(edit, "mode", value.as_str().into(), Placement::Top);
        } else if let Some(v) = new {
            doc::set_top_level(
                edit,
                key,
                doc::edit_value(v),
                Placement::SchemaOrder(schema),
            );
        }
    }
}

fn print_summary(header: &str, changes: &[Change]) {
    println!("{header}");
    let show = |v: &Option<Value>| v.as_ref().map(Value::to_string);
    for (k, old, new) in changes {
        match (show(old), show(new)) {
            (None, Some(new)) => println!("  {k}: (added) {new}"),
            (old, None) => println!("  {k}: {} → (none)", old.unwrap_or_else(|| "(none)".into())),
            (Some(old), Some(new)) => println!("  {k}: {old} → {new}"),
        }
    }
}

/// Run the editor. `None` when cancelled, else the changes to save.
fn run_editor(title: String, schema: &Schema, role: Role, data: &Table) -> Option<Vec<Change>> {
    let mut state = State::new(title, schema, role, data);
    if !state.has_rows() {
        return Some(Vec::new());
    }
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    let session = match Session::start() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot open the interactive editor: {e}");
            return None;
        }
    };
    session.redraw(&state, schema, color);
    loop {
        let key = match event::read() {
            Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => classify(k.code, k.modifiers),
            Ok(Event::Resize(..)) => {
                session.redraw(&state, schema, color);
                continue;
            }
            Ok(_) => continue,
            Err(_) => Key::Cancel,
        };
        match state.handle(key, schema) {
            Outcome::Continue => {}
            Outcome::Redraw => session.redraw(&state, schema, color),
            Outcome::Save => return Some(state.changes()),
            Outcome::Cancel => return None,
        }
    }
}

/// Map a key press to the editor's keys. Ctrl-C, Esc and q cancel.
pub fn classify(code: KeyCode, modifiers: KeyModifiers) -> Key {
    match code {
        KeyCode::Char('c') if modifiers.contains(KeyModifiers::CONTROL) => Key::Cancel,
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => Key::Cancel,
        KeyCode::Enter => Key::Enter,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        _ => Key::Other,
    }
}

/// Raw mode on the alternate screen with the cursor hidden; restored when
/// dropped, on every exit path including a panic.
struct Session;

impl Session {
    fn start() -> std::io::Result<Session> {
        terminal::enable_raw_mode()?;
        let session = Session;
        execute!(
            std::io::stdout(),
            terminal::EnterAlternateScreen,
            cursor::Hide
        )?;
        Ok(session)
    }

    /// Draw the body, the help block right under it, and the status pinned
    /// to the bottom row.
    fn redraw(&self, state: &State, schema: &Schema, color: bool) {
        // A terminal that reports no size (some pseudo-terminals) gets 80×24.
        let (cols, rows) = match terminal::size() {
            Ok((c, r)) if c > 0 && r > 0 => (c, r),
            _ => (80, 24),
        };
        let (cols, rows) = (usize::from(cols), usize::from(rows));
        let (body, help, status) = render::render(state, schema, color, cols);
        let status: Vec<&str> = status.lines().collect();
        let help: Vec<&str> = help.lines().collect();
        let max_body = rows.saturating_sub(status.len() + help.len() + 1);
        let lines: Vec<&str> = body.lines().collect();
        let start = render::scroll_start(&lines, max_body);
        let body: Vec<&str> = lines.into_iter().skip(start).take(max_body).collect();

        let mut out = String::from("\x1b[H\x1b[2J");
        out += &body.join("\r\n");
        out += "\r\n\r\n";
        out += &help.join("\r\n");
        let status_start = (rows + 1).saturating_sub(status.len()).max(1);
        for (i, line) in status.iter().enumerate() {
            out += &format!("\x1b[{};1H{line}", status_start + i);
        }
        let mut stdout = std::io::stdout();
        let _ = stdout.write_all(out.as_bytes());
        let _ = stdout.flush();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = execute!(
            std::io::stdout(),
            cursor::Show,
            terminal::LeaveAlternateScreen
        );
        let _ = terminal::disable_raw_mode();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(
            classify(KeyCode::Char('c'), KeyModifiers::CONTROL),
            Key::Cancel
        );
        assert_eq!(classify(KeyCode::Char('c'), KeyModifiers::NONE), Key::Other);
        assert_eq!(
            classify(KeyCode::Char('q'), KeyModifiers::NONE),
            Key::Cancel
        );
        assert_eq!(classify(KeyCode::Esc, KeyModifiers::NONE), Key::Cancel);
        assert_eq!(classify(KeyCode::Enter, KeyModifiers::NONE), Key::Enter);
        assert_eq!(classify(KeyCode::Left, KeyModifiers::NONE), Key::Left);
    }

    #[test]
    fn applying_changes_keeps_the_template_layout() {
        let schema = Schema::get();
        let text = crate::cmd::init::template(Role::Single);
        let mut edit: toml_edit::DocumentMut = text.parse().unwrap();
        let changes = vec![
            (
                "mode".to_string(),
                None,
                Some(Value::Text("greenfield".into())),
            ),
            (
                "ci_gate".to_string(),
                Some(Value::Text("none".into())),
                Some(Value::Text("advisory".into())),
            ),
            (
                "settle_up".to_string(),
                None,
                Some(Value::Text("gate".into())),
            ),
        ];
        apply(&mut edit, &changes, schema);
        let expected = text
            .replacen("mode = \"\"", "mode = \"greenfield\"", 1)
            .replacen("ci_gate = \"none\"", "ci_gate = \"advisory\"", 1)
            .replacen(
                "spec_graders = 1\n",
                "spec_graders = 1\nsettle_up = \"gate\"\n",
                1,
            );
        assert_eq!(edit.to_string(), expected);
    }
}
