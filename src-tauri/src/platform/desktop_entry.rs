//! Freedesktop `.desktop` files: parsing, visibility rules and the `Exec` line.
//!
//! Pure functions, no file access and no process spawning, so they are tested on every platform.
//! The `Exec` line is split into an argument list by the rules of the Desktop Entry specification and is
//! never given to a shell: `;`, `$(...)`, backticks and `|` are plain characters in an argument.

use std::collections::HashMap;

/// The longest `Exec` value that is parsed. Real files are far shorter.
const MAX_EXEC_BYTES: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    pub name: String,
    pub exec: String,
    pub icon: Option<String>,
    pub no_display: bool,
    pub hidden: bool,
    /// `Terminal=true`: the program needs a terminal window, which a planet launch does not provide.
    pub needs_terminal: bool,
    pub only_show_in: Vec<String>,
    pub not_show_in: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ExecError {
    #[error("the Exec line is empty or too long")]
    Invalid,
    #[error("a quote is not closed")]
    UnclosedQuote,
    #[error("the Exec line uses a field code that is not defined")]
    UnknownFieldCode,
}

/// Values the field codes may expand to. Orbit OS launches without files or URLs.
#[derive(Debug, Clone, Copy)]
pub struct FieldContext<'a> {
    pub name: &'a str,
    pub icon: Option<&'a str>,
    pub desktop_file: &'a str,
}

/// Reads the `[Desktop Entry]` group of a file. Returns `None` for anything that is not an application.
pub fn parse_entry(contents: &str) -> Option<DesktopEntry> {
    let mut in_group = false;
    let mut values: HashMap<&str, &str> = HashMap::new();
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_group = line == "[Desktop Entry]";
            continue;
        }
        if !in_group {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            // The first value wins; localized keys (`Name[de]`) are not used.
            values.entry(key.trim()).or_insert_with(|| value.trim());
        }
    }
    if values.get("Type").copied() != Some("Application") {
        return None;
    }
    let name = values.get("Name").copied().filter(|n| !n.is_empty())?;
    let exec = values.get("Exec").copied().filter(|e| !e.is_empty())?;
    Some(DesktopEntry {
        name: unescape_value(name),
        exec: exec.to_owned(),
        icon: values
            .get("Icon")
            .map(|v| unescape_value(v))
            .filter(|v| !v.is_empty()),
        no_display: is_true(values.get("NoDisplay")),
        hidden: is_true(values.get("Hidden")),
        needs_terminal: is_true(values.get("Terminal")),
        only_show_in: list(values.get("OnlyShowIn")),
        not_show_in: list(values.get("NotShowIn")),
    })
}

fn is_true(value: Option<&&str>) -> bool {
    value.is_some_and(|v| *v == "true")
}

fn list(value: Option<&&str>) -> Vec<String> {
    value
        .map(|v| {
            v.split(';')
                .filter(|part| !part.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The string escapes of the specification (`\s`, `\n`, `\t`, `\r`, `\\`).
fn unescape_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Whether the entry should be a planet on a desktop named in `current_desktops` (`XDG_CURRENT_DESKTOP`).
pub fn is_visible(entry: &DesktopEntry, current_desktops: &[String]) -> bool {
    if entry.no_display || entry.hidden {
        return false;
    }
    let is_current = |name: &String| {
        current_desktops
            .iter()
            .any(|c| c.eq_ignore_ascii_case(name))
    };
    if !entry.only_show_in.is_empty() && !entry.only_show_in.iter().any(is_current) {
        return false;
    }
    !entry.not_show_in.iter().any(is_current)
}

/// Splits an `Exec` value into the program and its arguments, without a shell.
pub fn exec_argv(exec: &str, context: &FieldContext<'_>) -> Result<Vec<String>, ExecError> {
    if exec.is_empty() || exec.len() > MAX_EXEC_BYTES || exec.contains('\0') {
        return Err(ExecError::Invalid);
    }
    let words = split_words(exec)?;
    let mut argv = Vec::with_capacity(words.len());
    for word in words {
        if let Some(expanded) = expand_codes(&word, context)? {
            argv.push(expanded);
        }
    }
    if argv.is_empty() || argv[0].is_empty() {
        return Err(ExecError::Invalid);
    }
    Ok(argv)
}

/// Whitespace separates arguments; double quotes group; inside quotes `\` escapes `"`, `` ` ``, `$` and `\`.
fn split_words(text: &str) -> Result<Vec<String>, ExecError> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut has_word = false;
    let mut in_quotes = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (in_quotes, c) {
            (true, '"') => in_quotes = false,
            (true, '\\') => match chars.next() {
                Some(next @ ('"' | '`' | '$' | '\\')) => current.push(next),
                Some(next) => {
                    current.push('\\');
                    current.push(next);
                }
                None => return Err(ExecError::UnclosedQuote),
            },
            (true, other) => current.push(other),
            (false, '"') => {
                in_quotes = true;
                has_word = true;
            }
            (false, ' ' | '\t') => {
                if has_word {
                    words.push(std::mem::take(&mut current));
                    has_word = false;
                }
            }
            (false, other) => {
                current.push(other);
                has_word = true;
            }
        }
    }
    if in_quotes {
        return Err(ExecError::UnclosedQuote);
    }
    if has_word {
        words.push(current);
    }
    Ok(words)
}

/// Field codes. `%f %F %u %U %d %D %n %N %v %m` stand for files or URLs and are dropped. `None` means the
/// argument held only dropped codes and disappears.
fn expand_codes(word: &str, context: &FieldContext<'_>) -> Result<Option<String>, ExecError> {
    if !word.contains('%') {
        return Ok(Some(word.to_owned()));
    }
    let mut out = String::with_capacity(word.len());
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('%') => out.push('%'),
            Some('c') => out.push_str(context.name),
            Some('k') => out.push_str(context.desktop_file),
            Some('i') => {
                if let Some(icon) = context.icon {
                    out.push_str("--icon=");
                    out.push_str(icon);
                }
            }
            Some('f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'v' | 'm') => {}
            _ => return Err(ExecError::UnknownFieldCode),
        }
    }
    if out.is_empty() {
        return Ok(None);
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONTEXT: FieldContext<'static> = FieldContext {
        name: "Sample App",
        icon: Some("sample-icon"),
        desktop_file: "/usr/share/applications/sample.desktop",
    };

    fn argv(exec: &str) -> Result<Vec<String>, ExecError> {
        exec_argv(exec, &CONTEXT)
    }

    #[test]
    fn parses_an_application_and_ignores_other_groups() {
        let text = "[Desktop Entry]\nType=Application\nName=Files\nName[de]=Dateien\nExec=nautilus %U\nIcon=org.gnome.Nautilus\n\n[Desktop Action new]\nName=New\nExec=other\n";
        let entry = parse_entry(text).expect("entry");
        assert_eq!(entry.name, "Files");
        assert_eq!(entry.exec, "nautilus %U");
        assert_eq!(entry.icon.as_deref(), Some("org.gnome.Nautilus"));
    }

    #[test]
    fn refuses_links_directories_and_entries_without_a_command() {
        assert!(parse_entry("[Desktop Entry]\nType=Link\nName=a\nExec=b\n").is_none());
        assert!(parse_entry("[Desktop Entry]\nType=Directory\nName=a\n").is_none());
        assert!(parse_entry("[Desktop Entry]\nType=Application\nName=a\n").is_none());
        assert!(parse_entry("not a desktop file").is_none());
    }

    #[test]
    fn hides_nodisplay_hidden_and_other_desktops() {
        let desktops = vec!["GNOME".to_owned(), "ubuntu:GNOME".to_owned()];
        let base = "[Desktop Entry]\nType=Application\nName=a\nExec=a\n";
        let entry = |extra: &str| parse_entry(&format!("{base}{extra}")).expect("entry");
        assert!(is_visible(&entry(""), &desktops));
        assert!(!is_visible(&entry("NoDisplay=true\n"), &desktops));
        assert!(!is_visible(&entry("Hidden=true\n"), &desktops));
        assert!(!is_visible(&entry("OnlyShowIn=KDE;XFCE;\n"), &desktops));
        assert!(is_visible(&entry("OnlyShowIn=kde;gnome;\n"), &desktops));
        assert!(!is_visible(&entry("NotShowIn=GNOME;\n"), &desktops));
    }

    #[test]
    fn drops_file_and_url_field_codes() {
        assert_eq!(argv("firefox %u").unwrap(), ["firefox"]);
        assert_eq!(argv("gimp-2.10 %F").unwrap(), ["gimp-2.10"]);
        assert_eq!(
            argv("app --name %c").unwrap(),
            ["app", "--name", "Sample App"]
        );
        assert_eq!(
            argv("app 100%% %k").unwrap(),
            ["app", "100%", "/usr/share/applications/sample.desktop"]
        );
    }

    #[test]
    fn icon_code_becomes_an_option_and_vanishes_without_an_icon() {
        assert_eq!(argv("app %i").unwrap(), ["app", "--icon=sample-icon"]);
        let bare = FieldContext {
            icon: None,
            ..CONTEXT
        };
        assert_eq!(exec_argv("app %i", &bare).unwrap(), ["app"]);
    }

    #[test]
    fn unknown_field_codes_are_refused() {
        assert_eq!(argv("app %z"), Err(ExecError::UnknownFieldCode));
        assert_eq!(argv("app 50%"), Err(ExecError::UnknownFieldCode));
    }

    #[test]
    fn quotes_group_words_and_their_escapes_apply() {
        assert_eq!(
            argv(r#""/opt/My App/run" --x"#).unwrap(),
            ["/opt/My App/run", "--x"]
        );
        assert_eq!(
            argv(r#"app "a \"quoted\" word""#).unwrap(),
            ["app", r#"a "quoted" word"#]
        );
        assert_eq!(
            argv(r#"app "cost \$5 \\ \`x\`""#).unwrap(),
            ["app", r"cost $5 \ `x`"]
        );
        assert_eq!(argv(r#"app """#).unwrap(), ["app", ""]);
    }

    #[test]
    fn an_open_quote_is_an_error() {
        assert_eq!(argv(r#"app "unfinished"#), Err(ExecError::UnclosedQuote));
    }

    #[test]
    fn shell_syntax_stays_inside_one_argument() {
        // Nothing here is interpreted: each line is argv, never a shell command.
        assert_eq!(argv("app a;b").unwrap(), ["app", "a;b"]);
        assert_eq!(argv("app $(touch_x)").unwrap(), ["app", "$(touch_x)"]);
        assert_eq!(argv("app `touch_x`").unwrap(), ["app", "`touch_x`"]);
        assert_eq!(argv("app a|b >out &").unwrap(), ["app", "a|b", ">out", "&"]);
        assert_eq!(
            argv(r#"app "$(touch x); echo `id`""#).unwrap(),
            ["app", "$(touch x); echo `id`"]
        );
        assert_eq!(
            argv("sh -c 'echo hi'").unwrap(),
            ["sh", "-c", "'echo", "hi'"]
        );
    }

    #[test]
    fn empty_oversized_and_nul_lines_are_invalid() {
        assert_eq!(argv(""), Err(ExecError::Invalid));
        assert_eq!(argv("   "), Err(ExecError::Invalid));
        assert_eq!(argv("%U"), Err(ExecError::Invalid));
        assert_eq!(argv("a\0b"), Err(ExecError::Invalid));
        assert_eq!(
            argv(&"a".repeat(MAX_EXEC_BYTES + 1)),
            Err(ExecError::Invalid)
        );
    }

    #[test]
    fn a_program_that_expands_to_nothing_is_invalid() {
        assert_eq!(argv(r#""" arg"#), Err(ExecError::Invalid));
    }
}
