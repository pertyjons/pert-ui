use super::*;
use std::time::Duration;

#[test]
fn sizes_show_in_decimal_units_and_round_into_the_next() {
    for (bytes, shown) in [
        (0, "0 B"),
        (999, "999 B"),
        (1000, "1.0 kB"),
        (1499, "1.5 kB"),
        (9949, "9.9 kB"),
        (9950, "10 kB"),
        (999_499, "999 kB"),
        (999_500, "1.0 MB"),
        (999_960, "1.0 MB"),
        (12_345_678, "12 MB"),
        (u64::MAX, "18 EB"),
    ] {
        assert_eq!(format_size(bytes), shown, "{bytes} bytes");
    }
}

#[test]
fn times_show_as_utc_dates_on_both_sides_of_the_epoch() {
    let at = |seconds: i64| {
        if seconds >= 0 {
            SystemTime::UNIX_EPOCH + Duration::from_secs(seconds.unsigned_abs())
        } else {
            SystemTime::UNIX_EPOCH - Duration::from_secs(seconds.unsigned_abs())
        }
    };
    for (seconds, shown) in [
        (0, "1970-01-01 00:00"),
        (59, "1970-01-01 00:00"),
        (951_782_400, "2000-02-29 00:00"),
        (1_733_843_045, "2024-12-10 15:04"),
        (-1, "1969-12-31 23:59"),
        (-86_400 * 365, "1969-01-01 00:00"),
    ] {
        assert_eq!(format_time_utc(at(seconds)), shown, "{seconds} s");
    }
    // Half a second before the epoch is still in its last second.
    let before = SystemTime::UNIX_EPOCH - Duration::from_millis(500);
    assert_eq!(format_time_utc(before), "1969-12-31 23:59");
}
