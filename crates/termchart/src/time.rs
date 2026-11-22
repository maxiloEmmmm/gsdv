//! 时间：UTC 毫秒时间戳与公历日期之间的换算、ISO 8601 解析、按日历单位加减。
//!
//! 只用标准库。时区按固定偏移处理（由宿主给出），不做夏令时。

/// 一天的毫秒数。
pub const DAY_MS: i64 = 86_400_000;
/// 一小时的毫秒数。
pub const HOUR_MS: i64 = 3_600_000;
/// 一分钟的毫秒数。
pub const MINUTE_MS: i64 = 60_000;
/// 一秒的毫秒数。
pub const SECOND_MS: i64 = 1_000;

/// 公历日期时间（UTC 或已加上偏移的本地时间）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DateTime {
    /// 年。
    pub year: i32,
    /// 月，1..=12。
    pub month: u32,
    /// 日，1..=31。
    pub day: u32,
    /// 时。
    pub hour: u32,
    /// 分。
    pub minute: u32,
    /// 秒。
    pub second: u32,
    /// 毫秒。
    pub millis: u32,
}

/// 从 1970-01-01 起的天数 → 公历日期（Howard Hinnant 的 civil_from_days）。
pub fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
}

/// 公历日期 → 从 1970-01-01 起的天数。
pub fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

impl DateTime {
    /// 时间戳（毫秒）→ 日期时间；`offset_ms` 为时区偏移。
    pub fn from_millis(ms: i64, offset_ms: i64) -> Self {
        let t = ms + offset_ms;
        let days = t.div_euclid(DAY_MS);
        let rest = t.rem_euclid(DAY_MS);
        let (year, month, day) = civil_from_days(days);
        Self {
            year,
            month,
            day,
            hour: (rest / HOUR_MS) as u32,
            minute: (rest % HOUR_MS / MINUTE_MS) as u32,
            second: (rest % MINUTE_MS / SECOND_MS) as u32,
            millis: (rest % SECOND_MS) as u32,
        }
    }

    /// 日期时间 → 时间戳（毫秒）；`offset_ms` 为该日期时间所在时区的偏移。
    pub fn to_millis(&self, offset_ms: i64) -> i64 {
        days_from_civil(self.year, self.month, self.day) * DAY_MS
            + i64::from(self.hour) * HOUR_MS
            + i64::from(self.minute) * MINUTE_MS
            + i64::from(self.second) * SECOND_MS
            + i64::from(self.millis)
            - offset_ms
    }

    /// 星期几，0 = 周日。
    pub fn weekday(&self) -> u32 {
        (days_from_civil(self.year, self.month, self.day) + 4).rem_euclid(7) as u32
    }
}

/// 解析 ISO 8601 日期或日期时间：`2026-11-21`、`2026-11-21T08:30`、
/// `2026-11-21 08:30:15.250Z`、`2026-11-21T08:30:15+08:00`。没有时区按 UTC。
pub fn parse_iso(text: &str) -> Option<i64> {
    let s = text.trim().as_bytes();
    let num = |range: std::ops::Range<usize>| -> Option<u32> {
        let part = s.get(range)?;
        if part.is_empty() || !part.iter().all(u8::is_ascii_digit) {
            return None;
        }
        std::str::from_utf8(part).ok()?.parse().ok()
    };
    if s.len() < 10 || s[4] != b'-' || s[7] != b'-' {
        return None;
    }
    let year = num(0..4)? as i32;
    let month = num(5..7)?;
    let day = num(8..10)?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut dt = DateTime {
        year,
        month,
        day,
        hour: 0,
        minute: 0,
        second: 0,
        millis: 0,
    };
    let mut pos = 10;
    let mut offset = 0i64;
    if pos < s.len() && (s[pos] == b'T' || s[pos] == b' ') {
        dt.hour = num(pos + 1..pos + 3)?;
        if s.get(pos + 3) != Some(&b':') {
            return None;
        }
        dt.minute = num(pos + 4..pos + 6)?;
        pos += 6;
        if s.get(pos) == Some(&b':') {
            dt.second = num(pos + 1..pos + 3)?;
            pos += 3;
            if s.get(pos) == Some(&b'.') {
                let start = pos + 1;
                let mut end = start;
                while end < s.len() && s[end].is_ascii_digit() {
                    end += 1;
                }
                if end == start {
                    return None;
                }
                let digits = &text.trim()[start..end.min(start + 3)];
                let scale = 10u32.pow(3 - digits.len() as u32);
                dt.millis = digits.parse::<u32>().ok()? * scale;
                pos = end;
            }
        }
        if dt.hour > 23 || dt.minute > 59 || dt.second > 60 {
            return None;
        }
    }
    match s.get(pos) {
        None => {}
        Some(b'Z') if pos + 1 == s.len() => {}
        Some(sign @ (b'+' | b'-')) => {
            let hours = i64::from(num(pos + 1..pos + 3)?);
            let minutes_at = if s.get(pos + 3) == Some(&b':') {
                pos + 4
            } else {
                pos + 3
            };
            let minutes = i64::from(num(minutes_at..minutes_at + 2)?);
            if minutes_at + 2 != s.len() {
                return None;
            }
            offset = (hours * 60 + minutes) * MINUTE_MS * if *sign == b'-' { -1 } else { 1 };
        }
        _ => return None,
    }
    Some(dt.to_millis(offset))
}

/// 解析日期：先按 ISO 8601（[`parse_iso`]），再按 JS `Date.parse` 常见的宽松写法：
/// `Jan 1 2000`、`January 1, 2000 08:30`、`1 Jan 2000`、`2000/01/02`、`01/02/2000`（美式 月/日/年）。
/// 没有时区按 UTC（渲染结果与运行环境无关）。
pub fn parse_date(text: &str) -> Option<i64> {
    parse_iso(text)
        .or_else(|| parse_year(text.trim()))
        .or_else(|| parse_loose(text))
}

/// 只有年份：`1875`（JS 按 ISO 日期解析，UTC 1 月 1 日）。
fn parse_year(text: &str) -> Option<i64> {
    if text.len() != 4 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let dt = DateTime {
        year: text.parse().ok()?,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
        millis: 0,
    };
    Some(dt.to_millis(0))
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

fn parse_loose(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || text.len() > 64 {
        return None;
    }
    let mut year: Option<i32> = None;
    let mut month: Option<u32> = None;
    let mut day: Option<u32> = None;
    let (mut hour, mut minute, mut second) = (0u32, 0u32, 0u32);
    let mut numbers: Vec<u32> = Vec::new();
    let mut pm = None;
    for token in text
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
    {
        let lower = token.to_ascii_lowercase();
        if token.contains(':') {
            let mut parts = token.split(':');
            hour = parts.next()?.parse().ok()?;
            minute = parts.next()?.parse().ok()?;
            second = parts.next().map_or(Some(0), |p| {
                p.split('.').next().and_then(|x| x.parse().ok())
            })?;
        } else if lower == "am" || lower == "pm" {
            pm = Some(lower == "pm");
        } else if lower == "utc" || lower == "gmt" || lower == "z" {
        } else if token.contains('/') || (token.contains('-') && token.len() > 3) {
            let parts: Vec<u32> = token
                .split(['/', '-'])
                .map(|p| p.parse().ok())
                .collect::<Option<_>>()?;
            match parts[..] {
                [a, b, c] if a > 31 => (year, month, day) = (Some(a as i32), Some(b), Some(c)),
                [a, b, c] => (month, day, year) = (Some(a), Some(b), Some(c as i32)),
                // `2000-03`：年-月。
                [a, b] if a > 31 => (year, month) = (Some(a as i32), Some(b)),
                // `01-02`：V8 按 月-日 解析，年份取 2001。
                [a, b] => (month, day, year) = (Some(a), Some(b), Some(2001)),
                _ => return None,
            }
        } else if let Some(m) = MONTHS
            .iter()
            .position(|m| lower.len() >= 3 && lower.starts_with(m))
        {
            month = Some(m as u32 + 1);
        } else if let Ok(n) = lower
            .trim_end_matches(['s', 't', 'n', 'd', 'r', 'h'])
            .parse::<u32>()
        {
            numbers.push(n);
        } else if ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
            .iter()
            .any(|d| lower.starts_with(d))
        {
            // 星期几：忽略。
        } else {
            return None;
        }
    }
    for n in numbers {
        if n > 31 && year.is_none() {
            year = Some(n as i32);
        } else if day.is_none() {
            day = Some(n);
        } else if year.is_none() {
            year = Some(n as i32);
        } else {
            return None;
        }
    }
    let (year, month, day) = (year?, month?, day.unwrap_or(1));
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    match pm {
        Some(true) if hour < 12 => hour += 12,
        Some(false) if hour == 12 => hour = 0,
        _ => {}
    }
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let dt = DateTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
        millis: 0,
    };
    Some(dt.to_millis(0))
}

/// 日历单位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unit {
    /// 毫秒。
    Millisecond,
    /// 秒。
    Second,
    /// 分。
    Minute,
    /// 时。
    Hour,
    /// 日。
    Day,
    /// 周（从周一开始）。
    Week,
    /// 月。
    Month,
    /// 年。
    Year,
}

/// 把时间戳向下取整到 `unit` 的 `step` 倍边界。
pub fn floor(ms: i64, unit: Unit, step: i64, offset_ms: i64) -> i64 {
    let step = step.max(1);
    let fixed = |size: i64| (ms + offset_ms).div_euclid(size * step) * size * step - offset_ms;
    match unit {
        Unit::Millisecond => fixed(1),
        Unit::Second => fixed(SECOND_MS),
        Unit::Minute => fixed(MINUTE_MS),
        Unit::Hour => fixed(HOUR_MS),
        Unit::Day => {
            let dt = DateTime::from_millis(ms, offset_ms);
            let day = (i64::from(dt.day) - 1) / step * step + 1;
            DateTime {
                day: day as u32,
                hour: 0,
                minute: 0,
                second: 0,
                millis: 0,
                ..dt
            }
            .to_millis(offset_ms)
        }
        Unit::Week => {
            let days = (ms + offset_ms).div_euclid(DAY_MS);
            // 1970-01-05 是周一。
            let monday = days - (days - 4).rem_euclid(7);
            (monday - (monday - 4).rem_euclid(7 * step)) * DAY_MS - offset_ms
        }
        Unit::Month => {
            let dt = DateTime::from_millis(ms, offset_ms);
            let month = (i64::from(dt.month) - 1) / step * step + 1;
            DateTime {
                month: month as u32,
                day: 1,
                hour: 0,
                minute: 0,
                second: 0,
                millis: 0,
                ..dt
            }
            .to_millis(offset_ms)
        }
        Unit::Year => {
            let dt = DateTime::from_millis(ms, offset_ms);
            let year = i64::from(dt.year).div_euclid(step) * step;
            DateTime {
                year: year as i32,
                month: 1,
                day: 1,
                hour: 0,
                minute: 0,
                second: 0,
                millis: 0,
            }
            .to_millis(offset_ms)
        }
    }
}

/// 加上 `count` 个日历单位。
pub fn add(ms: i64, unit: Unit, count: i64, offset_ms: i64) -> i64 {
    match unit {
        Unit::Millisecond => ms + count,
        Unit::Second => ms + count * SECOND_MS,
        Unit::Minute => ms + count * MINUTE_MS,
        Unit::Hour => ms + count * HOUR_MS,
        Unit::Day => ms + count * DAY_MS,
        Unit::Week => ms + count * 7 * DAY_MS,
        Unit::Month | Unit::Year => {
            let dt = DateTime::from_millis(ms, offset_ms);
            let months = if unit == Unit::Year {
                count * 12
            } else {
                count
            };
            let total = i64::from(dt.year) * 12 + i64::from(dt.month) - 1 + months;
            let year = total.div_euclid(12) as i32;
            let month = total.rem_euclid(12) as u32 + 1;
            let day = dt.day.min(days_in_month(year, month));
            DateTime {
                year,
                month,
                day,
                ..dt
            }
            .to_millis(offset_ms)
        }
    }
}

/// 某月天数。
pub fn days_in_month(year: i32, month: u32) -> u32 {
    let next = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    (days_from_civil(next.0, next.1, 1) - days_from_civil(year, month, 1)) as u32
}

#[cfg(test)]
#[path = "time_test.rs"]
mod tests;
