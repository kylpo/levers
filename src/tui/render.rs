//! Drawing the editor as text. Pure: the session writes what this returns.

use crate::schema::Schema;
use crate::tui::model::{Entry, NO_MODE, State};
use crate::value::Value;

const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const YELLOW: &str = "\x1b[33m";
const CYAN: &str = "\x1b[36m";
const RESET: &str = "\x1b[0m";
/// The saved value: gray background, bright white text.
const ANCHOR: &str = "\x1b[100m\x1b[97m";
/// The cursor's value: reverse video.
const FOCUS: &str = "\x1b[7m";
/// A value the active mode is masking onto the lever: blue background.
const OVERLAY: &str = "\x1b[44m\x1b[97m";

fn ansi(text: &str, code: &str, color: bool) -> String {
    if color {
        format!("{code}{text}{RESET}")
    } else {
        text.to_string()
    }
}

/// Shorten `s` to `width` characters, ending in an ellipsis.
pub fn truncate(s: &str, width: usize) -> String {
    let n = s.chars().count();
    if n <= width {
        return s.to_string();
    }
    if width <= 1 {
        return s.chars().take(width).collect();
    }
    s.chars()
        .take(width - 1)
        .chain(std::iter::once('…'))
        .collect()
}

/// `name: desc` truncated to `budget`, with `name_code` on the name only.
fn help_line(name: &str, desc: &str, name_code: &str, budget: usize, color: bool) -> String {
    let plain = if desc.is_empty() {
        name.to_string()
    } else {
        format!("{name}: {desc}")
    };
    let plain = truncate(&plain, budget);
    if plain.is_empty() {
        return String::new();
    }
    match plain.find(": ") {
        Some(i) => format!("  {}{}", ansi(&plain[..i], name_code, color), &plain[i..]),
        None => format!("  {}", ansi(&plain, name_code, color)),
    }
}

/// One row's enum as a strip. `focus` (the cursor's value) wins over
/// `overlay` (the mode's), which wins over `anchor` (the saved value).
/// A disabled row shows no focus.
pub fn value_strip(
    values: &[String],
    anchor: Option<&str>,
    focus: Option<&str>,
    color: bool,
    enabled: bool,
    overlay: Option<&str>,
) -> String {
    values
        .iter()
        .map(|v| {
            let is = |x: Option<&str>| x == Some(v.as_str());
            match () {
                _ if enabled && is(focus) && color => format!("{FOCUS} {v} {RESET}"),
                _ if enabled && is(focus) => format!("[{v}]"),
                _ if is(overlay) && color => format!("{OVERLAY} {v} {RESET}"),
                _ if is(overlay) => format!("<{v}>"),
                _ if is(anchor) && color => format!("{ANCHOR} {v} {RESET}"),
                _ if is(anchor) => format!("({v})"),
                _ => format!(" {v} "),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn shown(v: Option<&Value>) -> Option<String> {
    v.map(Value::to_string)
}

/// The two-line help block for the focused row: the lever, then its value.
fn help_lines(state: &State, schema: &Schema, color: bool, cols: usize) -> [String; 2] {
    let (mut n1, mut d1, mut n2, mut d2) =
        (String::new(), String::new(), String::new(), String::new());
    match state.entries.get(state.selected) {
        Some(Entry::Mode) => {
            n1 = "mode".into();
            d1 = "Overlay preset — temporarily masks levers without changing saved values.".into();
            match &state.mode_current {
                None => {
                    n2 = NO_MODE.into();
                    d2 = "No overlay active; saved values are in effect.".into();
                }
                Some(m) => {
                    let field = |f: &str| {
                        state
                            .modes
                            .get(m)
                            .and_then(|d| d.get(f))
                            .and_then(toml::Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                    };
                    n2 = field("label").unwrap_or_else(|| m.clone());
                    d2 = field("description").unwrap_or_default();
                }
            }
        }
        Some(Entry::Row(k)) => {
            n1 = k.clone();
            d1 = schema.levers[k].description.clone().unwrap_or_default();
            match state.current[k].as_ref() {
                None => {
                    n2 = "—".into();
                    d2 = "no value chosen yet".into();
                }
                Some(v) => {
                    n2 = v.to_string();
                    d2 = schema
                        .value_description(k, v)
                        .unwrap_or_default()
                        .to_string();
                }
            }
        }
        _ => {}
    }
    let budget = cols.saturating_sub(2);
    [
        help_line(&n1, &d1, &format!("{BOLD}{CYAN}"), budget, color),
        help_line(&n2, &d2, BOLD, budget, color),
    ]
}

/// The editor as (body, help, status).
pub fn render(
    state: &State,
    schema: &Schema,
    color: bool,
    cols: usize,
) -> (String, String, String) {
    let mut lines = vec![ansi(&state.title, BOLD, color), String::new()];
    let overlay = state.overlay();
    for (i, entry) in state.entries.iter().enumerate() {
        let focused = i == state.selected;
        let marker = if focused {
            ansi("►", CYAN, color)
        } else {
            " ".into()
        };
        match entry {
            Entry::Header(label) => {
                lines.push(String::new());
                lines.push(ansi(&format!("  {label}"), DIM, color));
            }
            Entry::Mode => {
                let change = if state.mode_current != state.mode_initial {
                    ansi("*", YELLOW, color)
                } else {
                    " ".into()
                };
                let display: Vec<String> = state
                    .mode_values
                    .iter()
                    .map(|m| m.clone().unwrap_or_else(|| NO_MODE.into()))
                    .collect();
                let anchor = state.mode_initial.clone().unwrap_or_else(|| NO_MODE.into());
                let focus = state.mode_current.clone().unwrap_or_else(|| NO_MODE.into());
                let strip = value_strip(&display, Some(&anchor), Some(&focus), color, true, None);
                lines.push(format!("{marker} {change} {:<22} {strip}", "mode"));
                lines.push(String::new());
            }
            Entry::Row(key) => {
                let cur = shown(state.current[key].as_ref());
                let init = shown(state.initial[key].as_ref());
                let enabled = state.enabled(key, schema);
                let values: Vec<String> = schema.levers[key]
                    .values
                    .iter()
                    .map(Value::to_string)
                    .collect();
                let overlay_val = enabled
                    .is_ok()
                    .then(|| overlay.get(key).map(crate::output::plain))
                    .flatten();
                let strip = value_strip(
                    &values,
                    init.as_deref(),
                    cur.as_deref(),
                    color,
                    enabled.is_ok(),
                    overlay_val.as_deref(),
                );
                match enabled {
                    Err(reason) => {
                        let row = format!("{marker}   {key:<22} {strip}    {reason}");
                        lines.push(ansi(&row, DIM, color));
                    }
                    Ok(()) => {
                        let change = if cur != init {
                            ansi("*", YELLOW, color)
                        } else {
                            " ".into()
                        };
                        let suffix = match (&overlay_val, &state.mode_current) {
                            (Some(_), Some(m)) => ansi(&format!("  (mode: {m})"), DIM, color),
                            _ => String::new(),
                        };
                        lines.push(format!("{marker} {change} {key:<22} {strip}{suffix}"));
                    }
                }
            }
        }
    }
    let body = lines.join("\n");

    let rule = format!(
        "  {}",
        ansi(&"─".repeat(cols.saturating_sub(4)), DIM, color)
    );
    let [h1, h2] = help_lines(state, schema, color, cols);
    let help = [rule, h1, h2].join("\n");

    let keys = ansi("  ↑↓ row   ←→ value   ⏎ save   esc/q cancel", DIM, color);
    let has_modes = !state.modes.is_empty();
    let legend = if color {
        let mut l = format!(
            "  {FOCUS} focus {RESET}{DIM} saves on enter    {RESET}{ANCHOR} anchor {RESET}{DIM} restored on esc{RESET}"
        );
        if has_modes {
            l += &format!("    {OVERLAY} mode-overlay {RESET}{DIM} active mode masks this{RESET}");
        }
        l
    } else {
        let mut l = "  [focus] saves on enter    (anchor) restored on esc".to_string();
        if has_modes {
            l += "    <overlay> mode-overlay";
        }
        l
    };
    (body, help, format!("{keys}\n{legend}"))
}

/// The first body line to show so the focused row (marked `►`) fits in
/// `height` lines, with a line of context below it when there is room.
pub fn scroll_start(lines: &[&str], height: usize) -> usize {
    if lines.len() <= height || height == 0 {
        return 0;
    }
    let focus = lines.iter().position(|l| l.contains('►')).unwrap_or(0);
    let last_start = lines.len() - height;
    (focus + 2).saturating_sub(height).min(last_start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::Role;
    use crate::tui::model::Key;

    fn state() -> State {
        let data = crate::cmd::init::template(Role::Single).parse().unwrap();
        State::new(
            "levers set — x  (role=single)".into(),
            Schema::get(),
            Role::Single,
            &data,
        )
    }

    #[test]
    fn strip_marks_focus_overlay_and_anchor() {
        let v: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        assert_eq!(
            value_strip(&v, Some("a"), Some("b"), false, true, Some("c")),
            "(a) [b] <c>  d "
        );
        // Disabled: no focus; the anchor still shows.
        assert_eq!(
            value_strip(&v, Some("a"), Some("a"), false, false, None),
            "(a)  b   c   d "
        );
    }

    #[test]
    fn scrolls_to_keep_the_focused_row_visible() {
        let lines: Vec<String> = (0..30).map(|i| format!("row {i}")).collect();
        let mut v: Vec<&str> = lines.iter().map(String::as_str).collect();
        assert_eq!(scroll_start(&v, 40), 0); // everything fits
        v[3] = "► near the top";
        assert_eq!(scroll_start(&v, 10), 0);
        v[3] = "row 3";
        v[20] = "► further down";
        assert_eq!(scroll_start(&v, 10), 12); // rows 12..=21: focus plus one below
        v[20] = "row 20";
        v[29] = "► last";
        assert_eq!(scroll_start(&v, 10), 20);
    }

    #[test]
    fn truncates_with_an_ellipsis() {
        assert_eq!(truncate("abcdef", 4), "abc…");
        assert_eq!(truncate("abc", 4), "abc");
        assert_eq!(truncate("abc", 0), "");
    }

    #[test]
    fn body_without_color() {
        let (body, help, status) = render(&state(), Schema::get(), false, 60);
        let lines: Vec<&str> = body.lines().collect();
        assert_eq!(lines[0], "levers set — x  (role=single)");
        assert_eq!(
            lines[2],
            "►   mode                   [(none)]  prototype   greenfield   brownfield "
        );
        assert!(lines.contains(&"  Project context"));
        assert!(lines.contains(&"    ci_gate                [none]  advisory   gates_merge "));
        // ci_retry is gated off by ci_gate = none.
        assert!(
            lines.iter().any(|l| l.starts_with("    ci_retry")
                && l.ends_with("N/A while `ci_gate != gates_merge`"))
        );
        assert!(
            help.lines()
                .nth(1)
                .unwrap()
                .starts_with("  mode: Overlay preset")
        );
        assert!(help.lines().all(|l| l.chars().count() <= 60), "{help}");
        assert!(status.ends_with("<overlay> mode-overlay"));
    }

    #[test]
    fn a_change_is_starred_and_the_mode_overlay_shows() {
        let mut s = state();
        s.handle(Key::Right, Schema::get()); // mode → prototype
        let (body, _, _) = render(&s, Schema::get(), false, 80);
        assert!(
            body.contains("► * mode                   ((none)) [prototype]"),
            "{body}"
        );
        let ci_gate = body.lines().find(|l| l.contains(" ci_gate ")).unwrap();
        // ci_gate's saved value is also the overlay's, and focus wins over both.
        assert!(
            ci_gate.contains("[none]") && ci_gate.ends_with("(mode: prototype)"),
            "{ci_gate}"
        );
    }

    #[test]
    fn color_uses_escapes() {
        let (body, _, _) = render(&state(), Schema::get(), true, 80);
        assert!(body.contains(FOCUS) && body.contains(RESET));
    }
}
