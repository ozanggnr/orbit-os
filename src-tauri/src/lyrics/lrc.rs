//! LRC text from the lyrics service, parsed as untrusted input (UI-8c, ADR-0040).
//!
//! The text comes from a community database, so nothing in it is trusted: line count, line length and time
//! values are capped, control characters are dropped, and a malformed tag is skipped instead of failing the
//! whole file. Lyrics are never logged and never stored; this module only turns one string into lines.

/// More lines than this are cut off.
pub const MAX_LINES: usize = 2_000;
/// Longer lines are cut at this many characters.
pub const MAX_LINE_CHARS: usize = 500;
/// The largest minute value of a time tag (999 minutes).
const MAX_MINUTES: u32 = 999;
/// An `[offset:]` tag beyond this (ten minutes either way) is ignored.
const MAX_OFFSET_MS: i64 = 600_000;

/// One timed line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub time_ms: u32,
    pub text: String,
}

/// Parses synced lyrics. Lines are sorted by time. Time tags may repeat on one line; `[offset:+/-ms]` moves
/// every line (a positive offset makes lyrics appear sooner); other tags and word-level `<mm:ss.xx>` tags
/// are ignored. An empty line is kept as a gap, but two gaps in a row collapse into one.
pub fn parse_lrc(input: &str) -> Vec<Line> {
    let mut offset_ms: i64 = 0;
    let mut lines: Vec<Line> = Vec::new();
    'file: for raw in input.lines() {
        let mut rest = raw.trim_start_matches('\u{feff}').trim_start();
        let mut times: Vec<u32> = Vec::new();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else {
                break;
            };
            let tag = &stripped[..end];
            rest = stripped[end + 1..].trim_start();
            if let Some(ms) = parse_time(tag) {
                times.push(ms);
            } else if let Some(value) = tag.strip_prefix("offset:") {
                if let Some(parsed) = parse_offset(value) {
                    offset_ms = parsed;
                }
            }
            // Any other tag (ti:, ar:, al:, length:, ...) is metadata and is skipped.
        }
        if times.is_empty() {
            continue;
        }
        let text = clean_text(rest);
        for time in times {
            if lines.len() >= MAX_LINES {
                break 'file;
            }
            lines.push(Line {
                time_ms: time,
                text: text.clone(),
            });
        }
    }
    for line in &mut lines {
        let shifted = i64::from(line.time_ms) - offset_ms;
        line.time_ms = u32::try_from(shifted.max(0)).unwrap_or(u32::MAX);
    }
    lines.sort_by_key(|line| line.time_ms);
    collapse_gaps(lines)
}

fn collapse_gaps(lines: Vec<Line>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::with_capacity(lines.len());
    for line in lines {
        let repeats_gap =
            line.text.is_empty() && out.last().is_some_and(|last| last.text.is_empty());
        if !repeats_gap {
            out.push(line);
        }
    }
    out
}

/// `mm:ss`, `mm:ss.x`, `mm:ss.xx` or `mm:ss.xxx` (also with `:` before the fraction). Anything else is `None`.
fn parse_time(tag: &str) -> Option<u32> {
    let (minutes, rest) = tag.split_once(':')?;
    if minutes.is_empty() || minutes.len() > 3 || !minutes.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (seconds, fraction) = match rest.find(['.', ':']) {
        Some(at) => (&rest[..at], &rest[at + 1..]),
        None => (rest, ""),
    };
    if seconds.len() != 2 || !seconds.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if fraction.len() > 3 || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let minutes: u32 = minutes.parse().ok()?;
    let seconds: u32 = seconds.parse().ok()?;
    if minutes > MAX_MINUTES || seconds > 59 {
        return None;
    }
    let fraction_ms = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<u32>().ok()? * 100,
        2 => fraction.parse::<u32>().ok()? * 10,
        _ => fraction.parse::<u32>().ok()?,
    };
    Some(minutes * 60_000 + seconds * 1_000 + fraction_ms)
}

fn parse_offset(value: &str) -> Option<i64> {
    let parsed: i64 = value.trim().parse().ok()?;
    (parsed.abs() <= MAX_OFFSET_MS).then_some(parsed)
}

/// Removes word-level `<mm:ss.xx>` tags and control characters, trims, and limits the length.
fn clean_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(MAX_LINE_CHARS * 4));
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '<' {
            let mut tag = String::new();
            let mut closed = false;
            for next in chars.by_ref() {
                if next == '>' {
                    closed = true;
                    break;
                }
                tag.push(next);
                if tag.len() > 12 {
                    break;
                }
            }
            if closed && parse_time(&tag).is_some() {
                continue;
            }
            out.push('<');
            out.push_str(&tag);
            if closed {
                out.push('>');
            }
            continue;
        }
        if !is_unwanted(ch) {
            out.push(ch);
        }
    }
    out.trim().chars().take(MAX_LINE_CHARS).collect()
}

/// Plain lyrics: control characters dropped, lines and length capped, blank lines kept as paragraph gaps.
/// Control characters, zero-width characters and bidirectional overrides: they could hide or reorder text.
fn is_unwanted(ch: char) -> bool {
    ch.is_control()
        || matches!(ch, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

pub fn clean_plain(input: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for raw in input.lines().take(MAX_LINES) {
        let text: String = raw
            .chars()
            .filter(|ch| !is_unwanted(*ch))
            .take(MAX_LINE_CHARS)
            .collect();
        let text = text.trim().to_owned();
        if text.is_empty() && out.last().is_some_and(String::is_empty) {
            continue;
        }
        out.push(text);
    }
    out.join("\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(lines: &[Line]) -> Vec<u32> {
        lines.iter().map(|l| l.time_ms).collect()
    }

    #[test]
    fn two_and_three_digit_fractions_parse() {
        let lines = parse_lrc("[00:12.34] one\n[01:02.345]two\n[00:05]three\n[00:07.5]four");
        assert_eq!(times(&lines), [5_000, 7_500, 12_340, 62_345]);
        assert_eq!(lines[0].text, "three");
    }

    #[test]
    fn one_line_can_carry_several_timestamps() {
        let lines = parse_lrc("[00:10.00][00:30.00][01:00.00]chorus\n[00:20.00]verse");
        assert_eq!(times(&lines), [10_000, 20_000, 30_000, 60_000]);
        assert_eq!(lines[2].text, "chorus");
    }

    #[test]
    fn the_offset_tag_moves_every_line_and_never_goes_below_zero() {
        let lines = parse_lrc("[offset:+500]\n[00:01.00]a\n[00:00.20]b");
        assert_eq!(times(&lines), [0, 500]);
        let later = parse_lrc("[offset:-1000]\n[00:01.00]a");
        assert_eq!(times(&later), [2_000]);
        let absurd = parse_lrc("[offset:99999999]\n[00:01.00]a");
        assert_eq!(times(&absurd), [1_000]);
    }

    #[test]
    fn metadata_and_malformed_tags_are_skipped() {
        let text = "[ti:Song]\n[ar:Band]\n[al:Album]\n[length:03:30]\n[99:99.99]bad\n[00:xx.00]bad\n[0:5.1]bad\n[00:01.00 broken\n[00:02.00]good";
        let lines = parse_lrc(text);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "good");
    }

    #[test]
    fn word_level_tags_are_removed_but_other_angle_brackets_stay() {
        let lines = parse_lrc("[00:01.00]<00:01.00>Hel<00:01.40>lo <3 world <b>");
        assert_eq!(lines[0].text, "Hello <3 world <b>");
    }

    #[test]
    fn blank_lines_stay_as_gaps_but_do_not_repeat() {
        let lines = parse_lrc("[00:01.00]a\n[00:02.00]\n[00:03.00]\n[00:04.00]b");
        let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["a", "", "b"]);
    }

    #[test]
    fn a_huge_file_is_cut_at_the_line_cap() {
        let mut text = String::new();
        for i in 0..5_000 {
            text.push_str(&format!("[{:02}:{:02}.00]line {i}\n", i / 60 % 100, i % 60));
        }
        assert_eq!(parse_lrc(&text).len(), MAX_LINES);
    }

    #[test]
    fn a_long_line_is_cut_and_control_characters_are_dropped() {
        let long = "x".repeat(2_000);
        let lines = parse_lrc(&format!(
            "[00:01.00]{long}\n[00:02.00]a\u{0}b\u{7}c\u{200b}d"
        ));
        assert_eq!(lines[0].text.chars().count(), MAX_LINE_CHARS);
        assert_eq!(lines[1].text, "abcd");
    }

    #[test]
    fn windows_line_endings_a_bom_and_empty_input_are_fine() {
        let lines = parse_lrc("\u{feff}[00:01.00]a\r\n[00:02.00]b\r\n");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].text, "b");
        assert!(parse_lrc("").is_empty());
        assert!(parse_lrc("just words\nno tags").is_empty());
    }

    #[test]
    fn equal_timestamps_keep_their_order() {
        let lines = parse_lrc("[00:01.00]first\n[00:01.00]second");
        assert_eq!(lines[0].text, "first");
        assert_eq!(lines[1].text, "second");
    }

    #[test]
    fn zero_width_and_bidi_characters_are_dropped() {
        let line = parse_lrc("[00:01.00]a\u{202E}b\u{200B}c\u{FEFF}d");
        assert_eq!(line[0].text, "abcd");
        assert_eq!(clean_plain("x\u{2067}y"), "xy");
    }

    #[test]
    fn plain_text_is_cleaned_and_capped() {
        let cleaned = clean_plain("one\u{0}\n\n\n\ntwo \n");
        assert_eq!(cleaned, "one\n\ntwo");
        let many = "a\n".repeat(5_000);
        assert_eq!(clean_plain(&many).lines().count(), MAX_LINES);
    }
}
