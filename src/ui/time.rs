use gtk::glib;

use super::item::Group;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// Describes how long ago `then` was. Both times are Unix milliseconds.
pub fn relative(then: i64, now: i64) -> String {
    let seconds = (now - then).max(0) / 1000;
    match seconds {
        ..MINUTE => "Just now".into(),
        MINUTE..HOUR => format!("{} min ago", seconds / MINUTE),
        HOUR..DAY => format!("{} h ago", seconds / HOUR),
        _ if seconds < 2 * DAY => "1 day ago".into(),
        _ if seconds < 7 * DAY => format!("{} days ago", seconds / DAY),
        _ => glib::DateTime::from_unix_local(then / 1000)
            .and_then(|date| date.format("%e %b %Y"))
            .map(|date| date.trim().to_owned())
            .unwrap_or_default(),
    }
}

/// Start of today and of yesterday, as Unix milliseconds.
pub fn day_starts() -> Option<(i64, i64)> {
    let now = glib::DateTime::now_local().ok()?;
    let start = |date: &glib::DateTime| {
        let (year, month, day) = date.ymd();
        glib::DateTime::from_local(year, month, day, 0, 0, 0.0).map(|d| d.to_unix() * 1000)
    };
    Some((start(&now).ok()?, start(&now.add_days(-1).ok()?).ok()?))
}

pub fn group(then: i64, (today, yesterday): (i64, i64)) -> Group {
    if then >= today {
        Group::Today
    } else if then >= yesterday {
        Group::Yesterday
    } else {
        Group::Earlier
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_change_at_their_boundaries() {
        let now = 1_800_000_000_000;
        let ago = |seconds: i64| relative(now - seconds * 1000, now);
        assert_eq!(ago(0), "Just now");
        assert_eq!(ago(59), "Just now");
        assert_eq!(ago(60), "1 min ago");
        assert_eq!(ago(HOUR - 1), "59 min ago");
        assert_eq!(ago(HOUR), "1 h ago");
        assert_eq!(ago(DAY), "1 day ago");
        assert_eq!(ago(6 * DAY), "6 days ago");
        assert!(ago(30 * DAY).ends_with("2026"));
    }

    #[test]
    fn days_begin_at_midnight() {
        let days = (2000, 1000);
        assert_eq!(group(2000, days), Group::Today);
        assert_eq!(group(1999, days), Group::Yesterday);
        assert_eq!(group(999, days), Group::Earlier);
    }

    #[test]
    fn a_clock_moved_back_is_not_negative() {
        assert_eq!(relative(2000, 1000), "Just now");
    }
}
