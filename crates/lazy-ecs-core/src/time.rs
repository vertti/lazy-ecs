pub use jiff::Timestamp;
pub use jiff::tz::TimeZone;

#[must_use]
pub fn format_clock(timestamp: Timestamp, time_zone: &TimeZone) -> String {
    format(timestamp, time_zone, "%H:%M:%S")
}

#[must_use]
pub fn format_short(timestamp: Timestamp, time_zone: &TimeZone) -> String {
    format(timestamp, time_zone, "%m/%d %H:%M")
}

#[must_use]
pub fn format_full(timestamp: Timestamp, time_zone: &TimeZone) -> String {
    format(timestamp, time_zone, "%Y-%m-%d %H:%M:%S %:z")
}

fn format(timestamp: Timestamp, time_zone: &TimeZone, pattern: &str) -> String {
    timestamp
        .to_zoned_datetime(time_zone.clone())
        .strftime(pattern)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOON: &str = "2024-03-10T12:34:56Z";

    fn ts(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn zone(name: &str) -> TimeZone {
        TimeZone::get(name).unwrap()
    }

    #[test]
    fn utc() {
        let tz = TimeZone::UTC;
        assert_eq!(format_clock(ts(NOON), &tz), "12:34:56");
        assert_eq!(format_short(ts(NOON), &tz), "03/10 12:34");
        assert_eq!(format_full(ts(NOON), &tz), "2024-03-10 12:34:56 +00:00");
    }

    #[test]
    fn fixed_offsets_move_the_date() {
        let plus = TimeZone::fixed(jiff::tz::offset(5));
        let minus = TimeZone::fixed(jiff::tz::offset(-8));
        let late = ts("2024-12-31T22:05:09Z");
        assert_eq!(format_full(late, &plus), "2025-01-01 03:05:09 +05:00");
        assert_eq!(format_short(late, &plus), "01/01 03:05");
        let early = ts("2024-01-01T03:05:09Z");
        assert_eq!(format_full(early, &minus), "2023-12-31 19:05:09 -08:00");
        assert_eq!(format_clock(early, &minus), "19:05:09");
    }

    #[test]
    fn half_hour_offset() {
        let tz = zone("Asia/Kolkata");
        assert_eq!(format_full(ts(NOON), &tz), "2024-03-10 18:04:56 +05:30");
    }

    #[test]
    fn offset_follows_daylight_saving() {
        let tz = zone("America/New_York");
        let cases = [
            ("2024-03-10T06:59:59Z", "2024-03-10 01:59:59 -05:00"),
            ("2024-03-10T07:00:00Z", "2024-03-10 03:00:00 -04:00"),
            ("2024-11-03T05:59:59Z", "2024-11-03 01:59:59 -04:00"),
            ("2024-11-03T06:00:00Z", "2024-11-03 01:00:00 -05:00"),
        ];
        for (instant, expected) in cases {
            assert_eq!(format_full(ts(instant), &tz), expected, "{instant}");
        }
    }
}
