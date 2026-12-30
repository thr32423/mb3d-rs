//! Dates and times as the file lists show them: in the computer's local
//! time, written the way of its region (month first and a 12 hour clock in
//! the United States, day first with dots in most of Europe, the year
//! first elsewhere), or the way chosen in the settings.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;
use std::time::SystemTime;

/// How a date is written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    /// 2026-12-28 14:05
    Iso,
    /// 28.12.2026 14:05
    Dmy,
    /// 12/28/2026 2:05 PM
    Mdy,
}

/// The choice of the settings: 0 as on this computer, 1 [`Style::Iso`],
/// 2 [`Style::Dmy`], 3 [`Style::Mdy`].
static CHOICE: AtomicU8 = AtomicU8::new(0);

pub fn set_choice(k: u8) {
    CHOICE.store(k.min(3), Ordering::Relaxed);
}

pub fn choice() -> u8 {
    CHOICE.load(Ordering::Relaxed)
}

/// The style in use: the chosen one, else the computer's.
pub fn style() -> Style {
    match choice() {
        1 => Style::Iso,
        2 => Style::Dmy,
        3 => Style::Mdy,
        _ => system_style(),
    }
}

/// The style of the computer's region (asked once).
pub fn system_style() -> Style {
    static S: OnceLock<Style> = OnceLock::new();
    *S.get_or_init(|| region_style(&time_locale(|k| std::env::var(k).ok()).or_else(sys_locale::get_locale).unwrap_or_default()))
}

/// The locale the environment names for dates and times (`LC_ALL`, then
/// `LC_TIME`: a desktop in one language with the dates of another
/// region), if it names one.
fn time_locale(var: impl Fn(&str) -> Option<String>) -> Option<String> {
    ["LC_ALL", "LC_TIME"].iter().filter_map(|k| var(k)).find(|v| !v.is_empty() && v != "C" && v != "POSIX" && !v.starts_with("C."))
}

/// The style of a locale such as `en-US` or `de_DE.UTF-8`, by its region.
pub fn region_style(locale: &str) -> Style {
    let region = locale.split(['.', '@']).next().unwrap_or("").split(['-', '_']).skip(1).find(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_alphabetic())).unwrap_or("").to_ascii_uppercase();
    const MDY: [&str; 2] = ["US", "PH"];
    const DMY: [&str; 24] = ["AT", "BG", "BY", "CH", "CZ", "DE", "DK", "EE", "FI", "HR", "IS", "LI", "LU", "LV", "NO", "PL", "RO", "RS", "RU", "SI", "SK", "TR", "UA", "MK"];
    if MDY.contains(&region.as_str()) {
        Style::Mdy
    } else if DMY.contains(&region.as_str()) {
        Style::Dmy
    } else {
        Style::Iso
    }
}

/// A date and time in `style`.
pub fn format(style: Style, year: i32, month: u32, day: u32, hour: u32, minute: u32) -> String {
    match style {
        Style::Iso => format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}"),
        Style::Dmy => format!("{day:02}.{month:02}.{year:04} {hour:02}:{minute:02}"),
        Style::Mdy => format!("{month}/{day}/{year:04} {}:{minute:02} {}", if hour % 12 == 0 { 12 } else { hour % 12 }, if hour < 12 { "AM" } else { "PM" }),
    }
}

/// `t` in the computer's local time, in `style`.
pub fn local_in(style: Style, t: SystemTime) -> String {
    use chrono::{Datelike, Timelike};
    let d: chrono::DateTime<chrono::Local> = t.into();
    format(style, d.year(), d.month(), d.day(), d.hour(), d.minute())
}

/// `t` in the computer's local time, in the style in use.
pub fn local(t: SystemTime) -> String {
    local_in(style(), t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_region_decides_the_style() {
        assert_eq!(region_style("en-US"), Style::Mdy);
        assert_eq!(region_style("en_US.UTF-8"), Style::Mdy);
        assert_eq!(region_style("de-DE"), Style::Dmy);
        assert_eq!(region_style("pl_PL.UTF-8"), Style::Dmy);
        assert_eq!(region_style("sr-Latn-RS"), Style::Dmy);
        assert_eq!(region_style("en-GB"), Style::Iso);
        assert_eq!(region_style("ja-JP"), Style::Iso);
        assert_eq!(region_style("C"), Style::Iso);
        assert_eq!(region_style(""), Style::Iso);
    }

    #[test]
    fn the_time_locale_of_the_environment_comes_first() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
        assert_eq!(time_locale(env(&[("LC_TIME", "pl_PL.UTF-8"), ("LANG", "en_US.UTF-8")])), Some("pl_PL.UTF-8".to_string()));
        assert_eq!(time_locale(env(&[("LC_ALL", "de_DE.UTF-8"), ("LC_TIME", "pl_PL.UTF-8")])), Some("de_DE.UTF-8".to_string()));
        assert_eq!(time_locale(env(&[("LC_ALL", ""), ("LC_TIME", "C.UTF-8"), ("LANG", "en_US.UTF-8")])), None);
    }

    #[test]
    fn dates_in_the_three_styles() {
        assert_eq!(format(Style::Iso, 2026, 12, 28, 14, 5), "2026-12-28 14:05");
        assert_eq!(format(Style::Dmy, 2026, 12, 28, 14, 5), "28.12.2026 14:05");
        assert_eq!(format(Style::Mdy, 2026, 12, 28, 14, 5), "12/28/2026 2:05 PM");
        assert_eq!(format(Style::Mdy, 2026, 1, 3, 0, 30), "1/3/2026 12:30 AM");
        assert_eq!(format(Style::Mdy, 2026, 1, 3, 12, 0), "1/3/2026 12:00 PM");
    }
}
