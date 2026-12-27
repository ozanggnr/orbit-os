//! Reads the start time of a process from the text of `/proc/<pid>/stat` (M12a-2). Pure, so it is tested on
//! every platform. The start time, together with the pid, tells a recycled pid from the process that owned
//! a window earlier.

/// Field 22 of the stat line, in clock ticks since boot. The command name (field 2) sits in parentheses and
/// may hold spaces and parentheses, so the fields are counted from the last `)`.
pub fn start_time_ticks(stat_line: &str) -> Option<u64> {
    let after_name = stat_line.rsplit_once(')')?.1;
    // After the name come state (field 3), then fields 4 and on; the start time is field 22: index 19 here.
    after_name
        .split_whitespace()
        .nth(19)?
        .parse::<u64>()
        .ok()
        .filter(|ticks| *ticks != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "4242 (orbit-os) S 1 4242 4242 0 -1 4194560 12345 0 0 0 10 5 0 0 20 0 14 0 987654 123456789 5000 18446744073709551615 1 1 0 0 0 0 0 0 0 0 0 0 17 3 0 0 0 0 0";

    #[test]
    fn reads_the_start_time_field() {
        assert_eq!(start_time_ticks(LINE), Some(987_654));
    }

    #[test]
    fn a_name_with_spaces_and_parentheses_does_not_shift_the_fields() {
        let line = LINE.replace("(orbit-os)", "(my (odd) name)");
        assert_eq!(start_time_ticks(&line), Some(987_654));
    }

    #[test]
    fn a_short_or_broken_line_has_no_start_time() {
        assert_eq!(start_time_ticks(""), None);
        assert_eq!(start_time_ticks("1 (x) S 1 2 3"), None);
        assert_eq!(start_time_ticks("no parentheses at all"), None);
    }

    #[test]
    fn a_zero_start_time_cannot_prove_identity() {
        let line = LINE.replace("987654", "0");
        assert_eq!(start_time_ticks(&line), None);
    }
}
