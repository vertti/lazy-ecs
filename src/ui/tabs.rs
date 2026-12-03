use ratatui::text::Span;
use unicode_segmentation::UnicodeSegmentation as _;

const TAB_STOP: usize = 8;

pub(crate) fn expand_tabs(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut column = 0_usize;
    for cluster in line.graphemes(true) {
        if cluster == "\t" {
            let pad = TAB_STOP.saturating_sub(column.checked_rem(TAB_STOP).unwrap_or(0));
            out.extend(std::iter::repeat_n(' ', pad));
            column = column.saturating_add(pad);
        } else {
            out.push_str(cluster);
            column = column.saturating_add(Span::raw(cluster).width());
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
            ("界\tX", "界      X"),
            ("e\u{301}\tX", "e\u{301}       X"),
        ];
        for (input, expected) in cases {
            assert_eq!(expand_tabs(input), expected, "{input:?}");
        }
    }
}
