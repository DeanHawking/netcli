//! Text in columns.

/// Left-aligned columns separated by two spaces; no trailing blanks. The
/// header is underlined with dashes.
pub fn table(headers: &[&str], rows: &[Vec<String>]) -> String {
    let cols = headers.len();
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for r in rows {
        for (i, cell) in r.iter().enumerate().take(cols) {
            widths[i] = widths[i].max(cell.chars().count());
        }
    }
    let line = |cells: &[&str]| -> String {
        let mut s = String::new();
        for (i, c) in cells.iter().enumerate() {
            s.push_str(c);
            if i + 1 < cols {
                s.push_str(&" ".repeat(widths[i] - c.chars().count() + 2));
            }
        }
        format!("{}\n", s.trim_end())
    };
    let dashes: Vec<String> = widths.iter().map(|w| "-".repeat(*w)).collect();
    let mut out = line(headers);
    out.push_str(&line(
        &dashes.iter().map(String::as_str).collect::<Vec<_>>(),
    ));
    for r in rows {
        let cells: Vec<&str> = (0..cols)
            .map(|i| r.get(i).map(String::as_str).unwrap_or(""))
            .collect();
        out.push_str(&line(&cells));
    }
    out
}

/// `3d 02:11:05`, or `02:11:05` below one day.
pub fn uptime(secs: u64) -> String {
    let (d, h, m, s) = (
        secs / 86_400,
        secs % 86_400 / 3600,
        secs % 3600 / 60,
        secs % 60,
    );
    if d > 0 {
        format!("{d}d {h:02}:{m:02}:{s:02}")
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    }
}

/// Names and values, one pair per line.
pub fn aligned(lines: &[(&str, String)]) -> String {
    let width = lines.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
    let line = |(k, v): &(&str, String)| format!("{k:<width$}  {v}\n");
    lines.iter().map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_aligns_columns_and_underlines_headers() {
        let t = table(
            &["Name", "Up"],
            &[
                vec!["lan".to_string(), "yes".to_string()],
                vec!["wan6".to_string(), "no".to_string()],
            ],
        );
        assert_eq!(t, "Name  Up\n----  ---\nlan   yes\nwan6  no\n");
    }

    #[test]
    fn table_widths_follow_characters_not_bytes() {
        let t = table(&["A", "B"], &[vec!["Ü€".to_string(), "x".to_string()]]);
        assert_eq!(t, "A   B\n--  -\nÜ€  x\n");
    }

    #[test]
    fn table_with_no_rows_still_has_a_header() {
        assert_eq!(table(&["A", "B"], &[]), "A  B\n-  -\n");
    }

    #[test]
    fn table_tolerates_short_rows() {
        let t = table(&["A", "B"], &[vec!["1".to_string()]]);
        assert_eq!(t, "A  B\n-  -\n1\n");
    }

    #[test]
    fn uptime_formatting() {
        assert_eq!(uptime(0), "00:00:00");
        assert_eq!(uptime(3725), "01:02:05");
        assert_eq!(uptime(86_400), "1d 00:00:00");
        assert_eq!(uptime(3 * 86_400 + 2 * 3600 + 11 * 60 + 5), "3d 02:11:05");
    }
}
