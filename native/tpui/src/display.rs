use crate::protocol::ProviderSnapshotEntry;
use std::time::Duration;

pub fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// A count with its noun, such as "1 file" or "2 files".
pub fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        return format!("1 {noun}");
    }
    match noun.strip_suffix('y') {
        Some(stem) if !stem.ends_with(['a', 'e', 'o', 'u']) => format!("{count} {stem}ies"),
        _ if noun.ends_with(['s', 'x']) || noun.ends_with("ch") || noun.ends_with("sh") => format!("{count} {noun}es"),
        _ => format!("{count} {noun}s"),
    }
}

/// Strips trailing OS error code from error message.
pub fn error_text(error: &impl std::fmt::Display) -> String {
    let mut text = error.to_string();
    if let Some(at) = text.rfind(" (os error ") {
        text.truncate(at);
    }
    text
}

/// Shortens a path under `$HOME` to `~/…`.
pub fn home_relative(path: &std::path::Path) -> String {
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        if rest.as_os_str().is_empty() {
            return "~".to_owned();
        }
        return format!("~/{}", rest.display());
    }
    path.display().to_string()
}

/// Longest one-line summary kept for a tool call.
pub const SUMMARY_LENGTH: usize = 240;

/// Collapses newlines and runs of whitespace into a clean single-line summary of about
/// `max_chars` bytes. It ends with an ellipsis when text was left out.
pub fn single_line_summary(input: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(input.len().min(max_chars));
    let mut prev_ws = true;
    let mut is_cut = false;
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
        if out.len() >= max_chars {
            is_cut = chars.any(|ch| !ch.is_whitespace());
            break;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    if is_cut {
        out.push('…');
    }
    out
}

/// The first `max` characters, with an ellipsis when there are more.
pub fn head(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_owned(),
    }
}

/// Fallback provider display name before daemon provider list arrives.
pub fn provider_label_cow(id: &str) -> std::borrow::Cow<'static, str> {
    use std::borrow::Cow;
    match id {
        "claude" => Cow::Borrowed("Claude"),
        "codex" => Cow::Borrowed("Codex"),
        "opencode" => Cow::Borrowed("OpenCode"),
        "copilot" => Cow::Borrowed("GitHub Copilot"),
        "gemini" => Cow::Borrowed("Gemini"),
        "antigravity" => Cow::Borrowed("Antigravity"),
        "microagent" => Cow::Borrowed("Microagent"),
        "muse" => Cow::Borrowed("Muse Code"),
        "grok" => Cow::Borrowed("Grok Build"),
        "grok-cloud" => Cow::Borrowed("Grok Build Cloud"),
        _ => Cow::Owned(capitalize(id)),
    }
}

/// Whether `id` is a cloud provider listed below local providers in menus.
pub fn is_cloud_provider(id: &str) -> bool {
    id.ends_with("-cloud")
}

pub fn provider_label(id: &str) -> String {
    provider_label_cow(id).into_owned()
}

/// Provider display name from a daemon label or ID fallback, normalizing old Grok labels.
pub fn provider_entry_name<'a>(id: &str, label: Option<&'a str>) -> std::borrow::Cow<'a, str> {
    if let Some(label) = label.filter(|label| !label.is_empty()) {
        if id == "grok"
            && (label.eq_ignore_ascii_case("grok") || label.eq_ignore_ascii_case("grok cli"))
        {
            return std::borrow::Cow::Borrowed("Grok Build");
        }
        if id == "grok-cloud" && label.eq_ignore_ascii_case("grok cloud") {
            return std::borrow::Cow::Borrowed("Grok Build Cloud");
        }
        return std::borrow::Cow::Borrowed(label);
    }
    provider_label_cow(id)
}

/// The name the daemon reports for a provider, or one derived from its id, without allocating
/// for built-in providers when the daemon provides no custom label.
pub fn provider_name_cow<'a>(
    providers: &'a [ProviderSnapshotEntry],
    id: &str,
) -> std::borrow::Cow<'a, str> {
    let label = providers
        .iter()
        .find(|e| e.provider == id)
        .and_then(|e| e.label.as_deref());
    provider_entry_name(id, label)
}

/// The name the daemon reports for a provider, or one derived from its id.
pub fn provider_name(providers: &[ProviderSnapshotEntry], id: &str) -> String {
    provider_name_cow(providers, id).into_owned()
}

/// Provider model display name or trailing ID segment.
pub fn model_name<'a>(
    providers: &'a [ProviderSnapshotEntry],
    provider: &str,
    id: &'a str,
) -> &'a str {
    providers
        .iter()
        .find(|e| e.provider == provider)
        .and_then(|e| e.models.as_ref()?.iter().find(|m| m.id == id))
        .map(|m| m.label.as_str())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| id.rsplit('/').next().unwrap_or(id))
}

/// Fast parser for UTC ISO-8601 timestamps (`YYYY-MM-DDTHH:MM:SS(.frac)?Z`) with Howard Hinnant's
/// `days_from_civil` (<https://howardhinnant.github.io/date_algorithms.html#days_from_civil>).
/// Offsets and non-canonical forms go to `jiff::Timestamp::parse`.
pub fn parse_iso_secs(iso: &str) -> Option<i64> {
    let b = iso.as_bytes();
    if b.len() >= 20
        && b[4] == b'-'
        && b[7] == b'-'
        && b[10] == b'T'
        && b[13] == b':'
        && b[16] == b':'
        && b[b.len() - 1] == b'Z'
        && (b.len() == 20
            || (b[19] == b'.'
                && b.len() > 21
                && b[20..b.len() - 1].iter().all(u8::is_ascii_digit)))
    {
        let d2 = |i: usize| -> Option<i64> {
            let a = b[i].checked_sub(b'0')?;
            let c = b[i + 1].checked_sub(b'0')?;
            (a < 10 && c < 10).then(|| i64::from(a) * 10 + i64::from(c))
        };
        if let (Some(y_hi), Some(y_lo), Some(month), Some(day), Some(hour), Some(min), Some(sec)) =
            (d2(0), d2(2), d2(5), d2(8), d2(11), d2(14), d2(17))
        {
            let year = y_hi * 100 + y_lo;
            let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
            let max_day = match month {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                2 => if leap { 29 } else { 28 },
                _ => 0,
            };
            if (1..=max_day).contains(&day) && hour <= 23 && min <= 59 && sec <= 59 {
                let y = if month <= 2 { year - 1 } else { year };
                let era = y.div_euclid(400);
                let yoe = y.rem_euclid(400);
                let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
                let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
                let days = era * 146_097 + doe - 719_468;
                return Some(days * 86_400 + hour * 3_600 + min * 60 + sec);
            }
        }
    }
    iso.parse::<jiff::Timestamp>().ok().map(jiff::Timestamp::as_second)
}

/// The time a message takes to the daemon and back, in the largest unit that does not show zero.
pub fn format_latency(rtt: Duration) -> String {
    match rtt.as_nanos() {
        ns @ 0..1_000 => format!("{ns} ns"),
        ns @ 1_000..1_000_000 => format!("{} µs", ns / 1_000),
        ns => format!("{} ms", ns / 1_000_000),
    }
}

/// Formats a duration in seconds compactly, e.g. "42s", "1m 24s", "1h 5m".
pub fn format_duration_secs(secs: i64) -> String {
    let secs = secs.max(0);
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        let m = secs / 60;
        let s = secs % 60;
        if s == 0 {
            format!("{m}m")
        } else {
            format!("{m}m {s}s")
        }
    } else {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h {m}m")
        }
    }
}

/// Formats a line count compactly, e.g. "107", "1.2k", "45.4k".
pub fn format_compact_count(n: usize) -> String {
    if n >= 1_000_000 {
        format!("{:.1}m", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// How long before `now` something happened, such as "5m" or "3d".
pub fn relative_time(secs: i64, now: i64) -> String {
    let elapsed = now.saturating_sub(secs);
    let unit = match elapsed {
        ..3600 => 60,
        3600..86_400 => 3600,
        _ => 86_400,
    };
    crate::pane::changes_in(unit - elapsed.rem_euclid(unit));
    match elapsed {
        ..60 => "now".to_owned(),
        60..3600 => format!("{}m", elapsed / 60),
        3600..86_400 => format!("{}h", elapsed / 3600),
        _ => format!("{}d", elapsed / 86_400),
    }
}

/// The local time of an ISO timestamp, such as "14:32", or "Dec 24, 14:32" on another day.
pub(crate) fn clock_time_from_timestamp(timestamp: jiff::Timestamp) -> String {
    let zone = jiff::tz::TimeZone::system();
    let at = timestamp.to_zoned_datetime(zone.clone());
    let today = jiff::Timestamp::now().to_zoned_datetime(zone).date();
    let format = if at.date() == today {
        "%H:%M"
    } else {
        "%b %-d, %H:%M"
    };
    at.strftime(format).to_string()
}

pub fn clock_time(iso: &str) -> String {
    let Ok(timestamp) = iso.parse::<jiff::Timestamp>() else {
        return String::new();
    };
    clock_time_from_timestamp(timestamp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summary_that_was_cut_ends_with_an_ellipsis() {
        for (text, expected) in [
            ("ls  a\n-1", "ls a -1"),
            ("12345678", "12345678"),
            ("12345678 \n", "12345678"),
            ("123456789", "12345678…"),
            ("1234567 89", "1234567…"),
        ] {
            assert_eq!(single_line_summary(text, 8), expected, "{text:?}");
        }
        assert_eq!(head("rm -rf build", 12), "rm -rf build");
        assert_eq!(head("rm -rf build/", 12), "rm -rf build…");
    }

    #[test]
    fn home_relative_shortens_only_paths_under_home() {
        let Ok(home) = std::env::var("HOME") else {
            return;
        };
        let inside = std::path::Path::new(&home).join(".config/tpui/config.json");
        assert_eq!(home_relative(&inside), "~/.config/tpui/config.json");
        assert_eq!(home_relative(std::path::Path::new(&home)), "~");
        assert_eq!(
            home_relative(std::path::Path::new("/etc/paseo.json")),
            "/etc/paseo.json"
        );
    }

    #[test]
    fn error_texts_leave_out_the_system_code() {
        let refused = std::io::Error::from_raw_os_error(1);
        assert!(refused.to_string().contains("os error"));
        assert_eq!(error_text(&refused), "Operation not permitted");
        assert_eq!(error_text(&"it already ended"), "it already ended");
    }

    #[test]
    fn relative_time_picks_the_largest_unit() {
        for (elapsed, expected) in [
            (-5, "now"),
            (59, "now"),
            (60, "1m"),
            (3_599, "59m"),
            (3_600, "1h"),
            (86_400, "1d"),
        ] {
            assert_eq!(relative_time(1_000, 1_000 + elapsed), expected);
        }
        assert_eq!(format_duration_secs(42), "42s");
        assert_eq!(format_duration_secs(84), "1m 24s");
        assert_eq!(format_duration_secs(120), "2m");
        assert_eq!(format_duration_secs(3_660), "1h 1m");
        assert_eq!(format_compact_count(107), "107");
        assert_eq!(format_compact_count(45_400), "45.4k");
    }

    #[test]
    fn grok_provider_is_named_grok_build() {
        assert_eq!(provider_label("grok"), "Grok Build");
        assert_eq!(provider_label("grok-cloud"), "Grok Build Cloud");
        assert_eq!(provider_label("microagent"), "Microagent");
        assert_eq!(provider_entry_name("grok", Some("Grok")), "Grok Build");
        assert_eq!(provider_entry_name("grok", Some("Grok CLI")), "Grok Build");
        assert_eq!(provider_entry_name("grok", Some("Grok Work")), "Grok Work");
        assert_eq!(provider_entry_name("grok-cloud", Some("Grok Cloud")), "Grok Build Cloud");
        assert_eq!(provider_entry_name("grok-cloud", Some("Grok Build Cloud")), "Grok Build Cloud");
    }
}
