//! JSON 指针 → 源码里的行列：警告与 schema 错误报出具体位置（`serde_json::Value` 不带位置）。
//!
//! 只做定位用的最小扫描：跳过空白、字符串（含转义）、数字与字面量，按指针逐段走进对象 / 数组。源码不是合法
//! JSON 或指针不存在时返回 `None`（报告里就没有位置）。

/// 指针（`/plugins/2/type`，`~1` / `~0` 按 RFC 6901 转义）在源码里的位置（行、列，从 1 开始，列按字符数）：
/// 对象成员指向键，数组元素指向元素开头。空指针指向根。
///
/// 示例：`locate("{\n  \"a\": [1, {\"b\": 2}]\n}", "/a/1/b")` -> `Some((2, 13))`。
pub fn locate(src: &str, pointer: &str) -> Option<(usize, usize)> {
    let b = src.as_bytes();
    let mut i = ws(b, 0);
    let segs: Vec<String> = if pointer.is_empty() {
        Vec::new()
    } else {
        pointer
            .strip_prefix('/')?
            .split('/')
            .map(|s| s.replace("~1", "/").replace("~0", "~"))
            .collect()
    };
    let mut at = i;
    for seg in &segs {
        match b.get(i)? {
            b'{' => {
                i = ws(b, i + 1);
                loop {
                    if b.get(i)? == &b'}' {
                        return None;
                    }
                    let key_start = i;
                    let key_end = skip_string(b, i)?;
                    let key: String = serde_json::from_slice(&b[key_start..key_end]).ok()?;
                    i = ws(b, key_end);
                    if b.get(i)? != &b':' {
                        return None;
                    }
                    i = ws(b, i + 1);
                    if &key == seg {
                        at = key_start;
                        break;
                    }
                    i = ws(b, skip_value(b, i)?);
                    match b.get(i)? {
                        b',' => i = ws(b, i + 1),
                        _ => return None,
                    }
                }
            }
            b'[' => {
                let want: usize = seg.parse().ok()?;
                i = ws(b, i + 1);
                for _ in 0..want {
                    if b.get(i)? == &b']' {
                        return None;
                    }
                    i = ws(b, skip_value(b, i)?);
                    match b.get(i)? {
                        b',' => i = ws(b, i + 1),
                        _ => return None,
                    }
                }
                if b.get(i)? == &b']' {
                    return None;
                }
                at = i;
            }
            _ => return None,
        }
    }
    if segs.is_empty() {
        at = i;
    }
    let before = src.get(..at)?;
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    Some((line, col))
}

/// 跳过空白。示例：`ws(b" \n x", 0)` -> 3。
fn ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r') {
        i += 1;
    }
    i
}

/// 跳过一个字符串（`i` 在开头的引号上），返回结束引号之后的位置。示例：`"a\"b"` -> 6。
fn skip_string(b: &[u8], i: usize) -> Option<usize> {
    if b.get(i)? != &b'"' {
        return None;
    }
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b'"' => return Some(j + 1),
            _ => j += 1,
        }
    }
    None
}

/// 跳过一个值（对象、数组按括号深度，字符串按引号），返回值之后的位置。示例：`{"a":[1]} ,` -> 9。
fn skip_value(b: &[u8], i: usize) -> Option<usize> {
    match b.get(i)? {
        b'"' => skip_string(b, i),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut j = i;
            while j < b.len() {
                match b[j] {
                    b'"' => {
                        j = skip_string(b, j)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(j + 1);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            None
        }
        _ => {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r')
            {
                j += 1;
            }
            (j > i).then_some(j)
        }
    }
}
