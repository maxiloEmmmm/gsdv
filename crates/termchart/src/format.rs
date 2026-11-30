//! 格式化：d3-format 子集（数值）与 strftime 子集（时间），以及刻度标签的自动格式。
//!
//! d3-format 规格：`[[fill]align][sign][symbol][0][width][,][.precision][~][type]`，
//! 支持类型 `e f g r s % d x X b o c` 与空类型。

use crate::time::{DateTime, Unit};

/// 最短的十进制表示（去掉无意义的尾零），用于默认显示。
pub fn shortest(value: f64) -> String {
    if value.is_nan() {
        return String::new();
    }
    if value.is_infinite() {
        return if value > 0.0 {
            "∞".into()
        } else {
            "-∞".into()
        };
    }
    if value == value.trunc() && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    let abs = value.abs();
    if !(1e-6..1e15).contains(&abs) {
        return format!("{value:e}");
    }
    let text = format!("{:.12}", value);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    // 浮点误差：0.1 + 0.2 → 0.30000000000000004，按 12 位有效数字截断后再去尾零。
    let digits = 12usize.saturating_sub(abs.log10().floor().max(0.0) as usize + 1);
    let rounded = format!("{:.*}", digits, value);
    let rounded = rounded.trim_end_matches('0').trim_end_matches('.');
    if rounded.len() < text.len() {
        rounded.to_string()
    } else {
        text.to_string()
    }
}

/// 保留 `digits` 位有效数字（数值）。
pub fn round_to_significant(value: f64, digits: i32) -> f64 {
    if value == 0.0 || !value.is_finite() {
        return value;
    }
    let magnitude = value.abs().log10().floor() as i32;
    let factor = 10f64.powi(digits - 1 - magnitude);
    (value * factor).round() / factor
}

/// ISO 8601（UTC）。整天时只输出日期。
pub fn iso(ms: i64) -> String {
    let dt = DateTime::from_millis(ms, 0);
    if dt.hour == 0 && dt.minute == 0 && dt.second == 0 && dt.millis == 0 {
        format!("{:04}-{:02}-{:02}", dt.year, dt.month, dt.day)
    } else if dt.millis == 0 {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
        )
    } else {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
            dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second, dt.millis
        )
    }
}

/// 解析后的 d3-format 规格。
#[derive(Debug, Clone, PartialEq)]
pub struct NumberFormat {
    fill: char,
    align: char,
    sign: char,
    symbol: Option<char>,
    zero: bool,
    width: usize,
    comma: bool,
    precision: Option<usize>,
    trim: bool,
    kind: Option<char>,
}

impl NumberFormat {
    /// 定点格式（`f`、`%`）能区分的最小数值间隔：`.0%` → 0.01，`.1f` → 0.1。其他格式（有效数字、
    /// SI 前缀、默认）返回 `None`。刻度步长要是它的整数倍，否则 2.5% 会显示成 3%。
    pub fn resolution(&self) -> Option<f64> {
        let p = self.precision? as i32;
        match self.kind {
            Some('f') => Some(10f64.powi(-p)),
            Some('%') => Some(10f64.powi(-p) / 100.0),
            _ => None,
        }
    }

    /// 解析规格；不合法时返回 `None`。
    pub fn parse(spec: &str) -> Option<NumberFormat> {
        let chars: Vec<char> = spec.chars().collect();
        let mut i = 0;
        let mut f = NumberFormat {
            fill: ' ',
            align: '>',
            sign: '-',
            symbol: None,
            zero: false,
            width: 0,
            comma: false,
            precision: None,
            trim: false,
            kind: None,
        };
        let is_align = |c: char| matches!(c, '<' | '>' | '^' | '=');
        if chars.len() >= 2 && is_align(chars[1]) {
            f.fill = chars[0];
            f.align = chars[1];
            i = 2;
        } else if chars.first().is_some_and(|&c| is_align(c)) {
            f.align = chars[0];
            i = 1;
        }
        if let Some(&c) = chars.get(i)
            && matches!(c, '-' | '+' | '(' | ' ')
        {
            f.sign = c;
            i += 1;
        }
        if let Some(&c) = chars.get(i)
            && matches!(c, '$' | '#')
        {
            f.symbol = Some(c);
            i += 1;
        }
        if chars.get(i) == Some(&'0') {
            f.zero = true;
            f.fill = '0';
            f.align = '=';
            i += 1;
        }
        while let Some(d) = chars.get(i).and_then(|c| c.to_digit(10)) {
            // 宽度夹到 MAX_WIDTH：`999999999999f` 不能填充上万亿个字符，也不能溢出。
            f.width = (f.width * 10 + d as usize).min(MAX_WIDTH);
            i += 1;
        }
        if chars.get(i) == Some(&',') {
            f.comma = true;
            i += 1;
        }
        if chars.get(i) == Some(&'.') {
            i += 1;
            let mut p = 0;
            let start = i;
            while let Some(d) = chars.get(i).and_then(|c| c.to_digit(10)) {
                p = (p * 10 + d as usize).min(1000);
                i += 1;
            }
            if i == start {
                return None;
            }
            f.precision = Some(p);
        }
        if chars.get(i) == Some(&'~') {
            f.trim = true;
            i += 1;
        }
        if let Some(&c) = chars.get(i) {
            if !"efgrs%dxXboc".contains(c) {
                return None;
            }
            f.kind = Some(c);
            i += 1;
        }
        // 与 d3 一样夹精度：g / r / s / p（以及不写类型时的默认 g）是 1..21，其余 0..20。
        f.precision = f.precision.map(|p| match f.kind {
            None | Some('g' | 'r' | 's' | 'p') => p.clamp(1, 21),
            _ => p.min(20),
        });
        (i == chars.len()).then_some(f)
    }

    /// 格式化一个数。
    pub fn format(&self, value: f64) -> String {
        if value.is_nan() {
            return String::new();
        }
        let negative = value < 0.0;
        let abs = value.abs();
        let (mut body, suffix) = match self.kind {
            Some('f') => (to_fixed(abs, self.precision.unwrap_or(6)), String::new()),
            Some('%') => (
                to_fixed(abs * 100.0, self.precision.unwrap_or(6)),
                "%".to_string(),
            ),
            Some('e') => (exp(abs, self.precision.unwrap_or(6)), String::new()),
            Some('d') => (format!("{}", abs.round() as i64), String::new()),
            Some('r') => (
                round_significant(abs, self.precision.unwrap_or(6)),
                String::new(),
            ),
            Some('g') => (general(abs, self.precision.unwrap_or(6)), String::new()),
            Some('s') => si(abs, self.precision.unwrap_or(6)),
            Some('x') => (format!("{:x}", abs.round() as i64), String::new()),
            Some('X') => (format!("{:X}", abs.round() as i64), String::new()),
            Some('b') => (format!("{:b}", abs.round() as i64), String::new()),
            Some('o') => (format!("{:o}", abs.round() as i64), String::new()),
            Some('c') => (
                char::from_u32(abs as u32)
                    .map(String::from)
                    .unwrap_or_default(),
                String::new(),
            ),
            _ => match self.precision {
                Some(p) => (general(abs, p), String::new()),
                None => (shortest(abs), String::new()),
            },
        };
        if (self.trim || self.kind.is_none()) && body.contains('.') && !body.contains('e') {
            body = body.trim_end_matches('0').trim_end_matches('.').to_string();
        }
        if self.comma {
            body = group_thousands(&body);
        }
        let prefix = match self.symbol {
            Some('$') => "$",
            Some('#') => match self.kind {
                Some('x' | 'X') => "0x",
                Some('b') => "0b",
                Some('o') => "0o",
                _ => "",
            },
            _ => "",
        };
        let is_zero = body.chars().all(|c| matches!(c, '0' | '.' | ','));
        let negative = negative && !is_zero;
        let sign = match (negative, self.sign) {
            (true, '(') => "(",
            (true, _) => "-",
            (false, '+') => "+",
            (false, ' ') => " ",
            _ => "",
        };
        let close = if negative && self.sign == '(' {
            ")"
        } else {
            ""
        };
        let core = format!("{prefix}{body}{suffix}{close}");
        let len = sign.chars().count() + core.chars().count();
        if len >= self.width {
            return format!("{sign}{core}");
        }
        let pad: String = std::iter::repeat_n(self.fill, self.width - len).collect();
        match self.align {
            '<' => format!("{sign}{core}{pad}"),
            '^' => {
                let half = pad.chars().count() / 2;
                let (l, r): (String, String) = (
                    pad.chars().take(half).collect(),
                    pad.chars().skip(half).collect(),
                );
                format!("{l}{sign}{core}{r}")
            }
            '=' => format!("{sign}{pad}{core}"),
            _ => format!("{pad}{sign}{core}"),
        }
    }
}

fn exp(value: f64, precision: usize) -> String {
    let text = format!("{:.*e}", precision, value);
    // Rust 输出 `1.5e3`，d3 输出 `1.5e+3`。
    match text.split_once('e') {
        Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
        _ => text,
    }
}

fn round_significant(value: f64, digits: usize) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let digits = digits.max(1) as i32;
    let magnitude = value.log10().floor() as i32;
    let decimals = (digits - 1 - magnitude).max(0) as usize;
    let factor = 10f64.powi(digits - 1 - magnitude);
    format!("{:.*}", decimals, (value * factor).round() / factor)
}

fn general(value: f64, digits: usize) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let magnitude = value.log10().floor() as i32;
    if magnitude < -6 || magnitude >= digits.max(1) as i32 {
        exp(value, digits.saturating_sub(1))
    } else {
        round_significant(value, digits)
    }
}

const SI: [&str; 17] = [
    "y", "z", "a", "f", "p", "n", "µ", "m", "", "k", "M", "G", "T", "P", "E", "Z", "Y",
];

fn si(value: f64, digits: usize) -> (String, String) {
    if value == 0.0 {
        return ("0".into(), String::new());
    }
    let exponent = ((value.log10() / 3.0).floor() as i32).clamp(-8, 8);
    let scaled = value / 10f64.powi(exponent * 3);
    let mut body = round_significant(scaled, digits);
    // 四舍五入进位到 1000（999.9k → 1000k）时升一档。
    if body.trim_end_matches('0').trim_end_matches('.').len() > 3
        && body.parse::<f64>().is_ok_and(|v| v >= 1000.0)
        && exponent < 8
    {
        body = round_significant(scaled / 1000.0, digits);
        return (body, SI[(exponent + 9) as usize].to_string());
    }
    (body, SI[(exponent + 8) as usize].to_string())
}

fn group_thousands(body: &str) -> String {
    let (int, frac) = match body.find(['.', 'e']) {
        Some(i) => body.split_at(i),
        None => (body, ""),
    };
    if !int.chars().all(|c| c.is_ascii_digit()) {
        return body.to_string();
    }
    let mut out = String::with_capacity(body.len() + int.len() / 3);
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out.push_str(frac);
    out
}

/// d3-format 宽度上限（d3 本身不限；这里防止恶意 spec 分配巨大的填充串）。
const MAX_WIDTH: usize = 1024;

/// JS `Number.prototype.toFixed`：按双精度的精确十进制值取整，正好在两数中间时取绝对值较大的
/// （Rust 的格式化是四舍六入五成双：2.5 → "2"，JS 是 "3"；-2.5 → "-3"）。`1.005` 的精确值略小于
/// 1.005，所以是 "1.00"（与 JS 相同）。绝对值 ≥ 1e21 时与 JS 一样退回 `String(x)`。
pub fn to_fixed(x: f64, precision: usize) -> String {
    if !x.is_finite() {
        return if x.is_nan() {
            "NaN".into()
        } else if x > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    if x.abs() >= 1e21 {
        return js_exponential(x);
    }
    let sign = if x < 0.0 && x != 0.0 { "-" } else { "" };
    let abs = x.abs();
    if !exact_tie(abs, precision) {
        let body = format!("{:.*}", precision, abs);
        // 舍入到 0 的负数：JS 的 (-0.001).toFixed(2) 是 "-0.00"。
        return format!("{sign}{body}");
    }
    // 精确的中点：多一位的展开正好以 5 结尾，去掉 5 后末位进一。
    let mut digits: Vec<u8> = format!("{:.*}", precision + 1, abs).into_bytes();
    digits.pop();
    if digits.last() == Some(&b'.') {
        digits.pop();
    }
    let mut i = digits.len();
    loop {
        if i == 0 {
            digits.insert(0, b'1');
            break;
        }
        i -= 1;
        match digits[i] {
            b'.' => continue,
            b'9' => digits[i] = b'0',
            d => {
                digits[i] = d + 1;
                break;
            }
        }
    }
    format!("{sign}{}", String::from_utf8(digits).unwrap_or_default())
}

/// `x` 的精确值是否正好落在保留 `precision` 位小数的两个数中间：`x·10^p` 是半整数，
/// 即 `x = 奇数·2^e` 且 `e = -(p+1)`（`x·2·10^p = 奇数·5^p·2^(e+p+1)` 是奇数）。
fn exact_tie(x: f64, precision: usize) -> bool {
    if x == 0.0 || !x.is_finite() {
        return false;
    }
    let bits = x.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i64;
    let frac = bits & ((1 << 52) - 1);
    let (mant, e) = if exp == 0 {
        (frac, -1074)
    } else {
        (frac | (1 << 52), exp - 1075)
    };
    let tz = i64::from(mant.trailing_zeros());
    e + tz == -(precision as i64 + 1)
}

/// JS `String(x)` 的指数形式（只用于 |x| ≥ 1e21）：`1e+21`、`1.5e+22`。
fn js_exponential(x: f64) -> String {
    let s = format!("{x:e}");
    match s.split_once('e') {
        Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
        _ => s,
    }
}

/// 按刻度步长选择小数位数的默认数值格式（类似 d3 的 `tickFormat`）。
pub fn tick_formatter(step: f64, max_abs: f64) -> NumberFormat {
    let step = step.abs();
    // 与 G2 一致不加千分位（G2：`String(prettyNumber(d))`）；只有超过 7 位的大数用 SI 前缀省地方。
    if max_abs >= 1e7 && step >= 1.0 {
        // 大数用 SI 前缀，有效数字按步长决定。
        let digits =
            (max_abs.log10().floor() - step.log10().floor() + 1.0).clamp(1.0, 6.0) as usize;
        return NumberFormat::parse(&format!(".{digits}~s")).expect("内置格式合法");
    }
    // 小数位数取能精确表示步长的最少位数：2.5 → 1 位，0.25 → 2 位，5 → 0 位。
    let decimals = if step > 0.0 && step.is_finite() {
        (0..=10)
            .find(|&d| {
                let scaled = step * 10f64.powi(d);
                (scaled - scaled.round()).abs() < 1e-6 * scaled.abs().max(1.0)
            })
            .unwrap_or(10) as usize
    } else {
        0
    };
    NumberFormat::parse(&format!(".{}f", decimals.min(10))).expect("内置格式合法")
}

/// strftime 子集：`%Y %y %m %d %e %H %I %M %S %L %p %b %B %a %A %j %%`。
pub fn time_format(ms: i64, pattern: &str, offset_ms: i64) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const DAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let dt = DateTime::from_millis(ms, offset_ms);
    let mut out = String::new();
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('Y') => out.push_str(&format!("{:04}", dt.year)),
            Some('y') => out.push_str(&format!("{:02}", dt.year.rem_euclid(100))),
            Some('m') => out.push_str(&format!("{:02}", dt.month)),
            Some('d') => out.push_str(&format!("{:02}", dt.day)),
            Some('e') => out.push_str(&format!("{:>2}", dt.day)),
            Some('H') => out.push_str(&format!("{:02}", dt.hour)),
            Some('I') => out.push_str(&format!("{:02}", (dt.hour + 11) % 12 + 1)),
            Some('M') => out.push_str(&format!("{:02}", dt.minute)),
            Some('S') => out.push_str(&format!("{:02}", dt.second)),
            Some('L') => out.push_str(&format!("{:03}", dt.millis)),
            Some('p') => out.push_str(if dt.hour < 12 { "AM" } else { "PM" }),
            Some('b') => out.push_str(&MONTHS[dt.month as usize - 1][..3]),
            Some('B') => out.push_str(MONTHS[dt.month as usize - 1]),
            Some('a') => out.push_str(&DAYS[dt.weekday() as usize][..3]),
            Some('A') => out.push_str(DAYS[dt.weekday() as usize]),
            Some('j') => {
                let start = crate::time::days_from_civil(dt.year, 1, 1);
                let day = crate::time::days_from_civil(dt.year, dt.month, dt.day) - start + 1;
                out.push_str(&format!("{day:03}"));
            }
            Some('%') => out.push('%'),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

/// dayjs / moment 风格的日期格式（G2 示例里 `format(d, "YYYY/M/D")` 这类写法）：`YYYY YY MM M
/// DD D HH H mm m ss s SSS`，`[...]` 原样输出，其他字符照抄。
///
/// 示例：`(2007-04-23 的毫秒, "YYYY/M/D", 0)` → `2007/4/23`；`"YYYY-MM-DD HH:mm"` → `2007-04-23 00:00`。
pub fn moment_format(ms: i64, pattern: &str, offset_ms: i64) -> String {
    let d = crate::time::DateTime::from_millis(ms, offset_ms);
    let year = d.year.to_string();
    let tokens: [(&str, String); 13] = [
        ("YYYY", year.clone()),
        ("YY", year[year.len().saturating_sub(2)..].to_string()),
        ("SSS", format!("{:03}", d.millis)),
        ("MM", format!("{:02}", d.month)),
        ("M", d.month.to_string()),
        ("DD", format!("{:02}", d.day)),
        ("D", d.day.to_string()),
        ("HH", format!("{:02}", d.hour)),
        ("H", d.hour.to_string()),
        ("mm", format!("{:02}", d.minute)),
        ("m", d.minute.to_string()),
        ("ss", format!("{:02}", d.second)),
        ("s", d.second.to_string()),
    ];
    let mut out = String::new();
    let mut rest = pattern;
    'outer: while let Some(c) = rest.chars().next() {
        if c == '[' {
            // 转义：`[at]` 输出 `at`。
            let end = rest.find(']').unwrap_or(rest.len());
            out.push_str(&rest[1..end]);
            rest = rest.get(end + 1..).unwrap_or("");
            continue;
        }
        for (t, v) in &tokens {
            if let Some(r) = rest.strip_prefix(t) {
                out.push_str(v);
                rest = r;
                continue 'outer;
            }
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// 按间隔 `step` 定小数位（d3 `precisionFixed`：`max(0, -exponent(step))`），去掉末尾的 0。
///
/// 示例：`(48539.82, 1000)` → `48540`；`(0.123456, 0.01)` → `0.12`；`(-30.0, 0.5)` → `-30`。
pub fn fixed_for_step(x: f64, step: f64) -> String {
    let step = step.abs();
    let digits = if step > 0.0 && step.is_finite() {
        (-step.log10().floor()).clamp(0.0, 15.0) as usize
    } else {
        0
    };
    let mut s = format!("{x:.digits$}");
    if s.contains('.') {
        s.truncate(s.trim_end_matches('0').trim_end_matches('.').len());
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}

/// G2 刻度标签的默认数值文字：`String(prettyNumber(x))`——先按 `toFixed(15)` 去掉浮点噪声，
/// 再按 JS `Number#toString` 输出（最短往返表示；≥ 1e21 或 < 1e-6 用指数）。
pub fn js_number(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let x = if x.abs() < 1e-15 {
        x
    } else {
        format!("{x:.15}").parse::<f64>().unwrap_or(x)
    };
    if x == 0.0 {
        return "0".into();
    }
    let abs = x.abs();
    if !(1e-6..1e21).contains(&abs) {
        let s = format!("{x:e}");
        return match s.split_once('e') {
            Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
            _ => s,
        };
    }
    format!("{x}")
}

/// d3 默认的多尺度时间格式（G2 时间轴刻度）：按时间戳落在哪一级日历边界上选格式——
/// 毫秒 `.%L`、秒 `:%S`、分 `%I:%M`、时 `%I %p`、日 `%a %d`（周日 `%b %d`）、月 `%B`、年 `%Y`。
pub fn d3_multi_time(ms: i64, offset_ms: i64) -> String {
    use crate::time::floor;
    let pattern = if floor(ms, Unit::Second, 1, offset_ms) < ms {
        ".%L"
    } else if floor(ms, Unit::Minute, 1, offset_ms) < ms {
        ":%S"
    } else if floor(ms, Unit::Hour, 1, offset_ms) < ms {
        "%I:%M"
    } else if floor(ms, Unit::Day, 1, offset_ms) < ms {
        "%I %p"
    } else if floor(ms, Unit::Month, 1, offset_ms) < ms {
        if DateTime::from_millis(ms, offset_ms).weekday() != 0 {
            "%a %d"
        } else {
            "%b %d"
        }
    } else if floor(ms, Unit::Year, 1, offset_ms) < ms {
        "%B"
    } else {
        "%Y"
    };
    time_format(ms, pattern, offset_ms)
}

/// 时间刻度的默认格式：按刻度单位选择最短而不含糊的写法。
pub fn time_tick_pattern(unit: Unit) -> &'static str {
    match unit {
        Unit::Millisecond => "%H:%M:%S.%L",
        Unit::Second => "%H:%M:%S",
        Unit::Minute | Unit::Hour => "%H:%M",
        Unit::Day | Unit::Week => "%m-%d",
        Unit::Month => "%Y-%m",
        Unit::Year => "%Y",
    }
}

#[cfg(test)]
#[path = "format_test.rs"]
mod tests;
