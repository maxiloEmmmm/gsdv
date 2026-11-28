use chrono::Datelike;
use chrono::format::{Item, Numeric, Pad, Parsed, StrftimeItems, parse};

use super::{Date, DateTime, format_temporal};

/// Year numbering for a picker. Example: Gregorian 2024 appears as Buddhist 2567.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum DateEra {
    /// Use Gregorian year numbers.
    #[default]
    Gregorian,
    /// Use the Thai solar calendar's Buddhist Era year numbers.
    Buddhist,
}

impl DateEra {
    /// Convert a Gregorian year for display. Example: 2024 becomes 2567 in Buddhist mode.
    pub(super) fn year(self, year: i32) -> i32 {
        year + self.year_offset()
    }

    /// Return the year-number difference. Example: Buddhist adds 543.
    fn year_offset(self) -> i32 {
        match self {
            Self::Gregorian => 0,
            Self::Buddhist => 543,
        }
    }

    /// Format a Gregorian date for display. Example: Buddhist %Y-%m-%d yields 2567-02-29.
    pub(super) fn format_date(self, date: Date, format: &str) -> String {
        self.format_date_or(date, format, || {
            if self == Self::Gregorian {
                date.to_string()
            } else {
                format!(
                    "{:04}-{:02}-{:02}",
                    self.year(date.year()),
                    date.month(),
                    date.day()
                )
            }
        })
    }

    /// Format a date or render the caller's period label when its format is incompatible.
    pub(super) fn format_date_or(
        self,
        date: Date,
        format: &str,
        fallback: impl FnOnce() -> String,
    ) -> String {
        format_temporal(
            date.format_with_items(self.items(format, date.year())),
            fallback,
        )
    }

    /// Format a timestamp with the displayed era's year. Example: 2567-02-29 09:15:00.
    pub(super) fn format_datetime(self, date: DateTime, format: &str) -> String {
        format_temporal(
            date.format_with_items(self.items(format, date.year())),
            || {
                if self == Self::Gregorian {
                    date.to_string()
                } else {
                    format!(
                        "{} {}",
                        self.format_date(date.date(), "%Y-%m-%d"),
                        date.time()
                    )
                }
            },
        )
    }

    /// Parse a displayed date into a Gregorian value. Example: 2567-02-29 becomes 2024-02-29.
    pub(super) fn parse_date(self, text: &str, format: &str) -> Option<Date> {
        self.parse(text, format)?.to_naive_date().ok()
    }

    /// Parse a displayed timestamp. Example: 2567-02-29 09:15:00 becomes 2024-02-29 09:15:00.
    pub(super) fn parse_datetime(self, text: &str, format: &str) -> Option<DateTime> {
        self.parse(text, format)?
            .to_naive_datetime_with_offset(0)
            .ok()
    }

    /// Decode year numbering before validating the Gregorian date, including leap days.
    fn parse(self, text: &str, format: &str) -> Option<Parsed> {
        let mut parsed = Parsed::new();
        parse(&mut parsed, text, StrftimeItems::new(format)).ok()?;
        if let Some(year) = parsed.year {
            parsed.year = Some(year.checked_sub(self.year_offset())?);
        }
        Some(parsed)
    }

    /// Supply an alternate full year inside a regular Chrono format.
    fn items(self, format: &str, year: i32) -> impl Iterator<Item = Item<'_>> + Clone {
        StrftimeItems::new(format).map(move |item| {
            if self == Self::Gregorian {
                return item;
            }
            let Item::Numeric(Numeric::Year, pad) = item else {
                return item;
            };
            let year = self.year(year);
            let text = match pad {
                Pad::None => year.to_string(),
                Pad::Space => format!("{year:4}"),
                Pad::Zero if (0..=9999).contains(&year) => format!("{year:04}"),
                Pad::Zero => format!("{year:+05}"),
            };
            Item::OwnedLiteral(text.into_boxed_str())
        })
    }
}
