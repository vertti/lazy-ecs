const TAB_STOP: usize = 8;

// ponytail: counts characters, not display columns; use unicode-width if wide text before a tab matters
pub(crate) fn expand_tabs(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut column = 0_usize;
    for c in line.chars() {
        if c == '\t' {
            let pad = TAB_STOP.saturating_sub(column.checked_rem(TAB_STOP).unwrap_or(0));
            out.extend(std::iter::repeat_n(' ', pad));
            column = column.saturating_add(pad);
        } else {
            out.push(c);
            column = column.saturating_add(1);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_expand_to_eight_column_stops() {
        let cases = [
            ("a\tb", "a       b"),
            ("\tx", "        x"),
            ("12345678\tx", "12345678        x"),
            ("ab\t\tc", "ab              c"),
            ("é\tx", "é       x"),
        ];
        for (input, expected) in cases {
            assert_eq!(expand_tabs(input), expected, "{input:?}");
        }
    }
}
