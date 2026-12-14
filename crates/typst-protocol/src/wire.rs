//! 载荷的编码原语：一个标签字节，然后是小端定长数字与 `u32` 长度前缀的字节串。

use std::fmt;

/// 载荷解不开：截断、标签不对、多出字节、UTF-8 错误等。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeError {
    /// 一行原因。示例：`"truncated payload"`。
    pub reason: String,
}

impl DecodeError {
    /// 带原因的错误。示例：`DecodeError::new("truncated payload")`。
    pub fn new(reason: impl Into<String>) -> DecodeError {
        DecodeError {
            reason: reason.into(),
        }
    }
}

impl fmt::Display for DecodeError {
    /// 示例：-> `bad typst-protocol payload: truncated payload`。
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "bad typst-protocol payload: {}", self.reason)
    }
}

impl std::error::Error for DecodeError {}

/// 写一个载荷。
pub struct Writer {
    /// 已写的字节（第一个是标签）。
    out: Vec<u8>,
}

impl Writer {
    /// 以标签开头的空载荷。示例：`Writer::new(b'Q').finish()` -> `[b'Q']`。
    pub fn new(tag: u8) -> Writer {
        Writer { out: vec![tag] }
    }

    /// 示例：`u8(1)` -> `[1]`。
    pub fn u8(&mut self, value: u8) {
        self.out.push(value);
    }

    /// 示例：`u32(1)` -> `[1, 0, 0, 0]`。
    pub fn u32(&mut self, value: u32) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }

    /// 示例：`u64(1)` -> 8 字节小端。
    pub fn u64(&mut self, value: u64) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }

    /// 示例：`u128(1)` -> 16 字节小端。
    pub fn u128(&mut self, value: u128) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }

    /// 示例：`f32(1.5)` -> IEEE 754 位的小端。
    pub fn f32(&mut self, value: f32) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }

    /// 示例：`f64(1.5)` -> IEEE 754 位的小端。
    pub fn f64(&mut self, value: f64) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }

    /// 长度前缀的字节串。示例：`bytes(b"ab")` -> `[2, 0, 0, 0, b'a', b'b']`。
    pub fn bytes(&mut self, value: &[u8]) {
        self.u32(value.len() as u32);
        self.out.extend_from_slice(value);
    }

    /// UTF-8 字符串（同 [`Writer::bytes`]）。示例：`str("ab")` -> `[2, 0, 0, 0, b'a', b'b']`。
    pub fn str(&mut self, value: &str) {
        self.bytes(value.as_bytes());
    }

    /// 写完的载荷。示例：`Writer::new(b'H').finish()` -> `[b'H']`。
    pub fn finish(self) -> Vec<u8> {
        self.out
    }
}

/// 读一个载荷。
pub struct Reader<'a> {
    /// 还没读的字节。
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    /// 检查标签并跳过它。示例：`Reader::new(b"Qxyz", b'Q')` -> 剩 `xyz`；标签不同 -> `Err`。
    pub fn new(payload: &'a [u8], tag: u8) -> Result<Reader<'a>, DecodeError> {
        match payload.split_first() {
            Some((&first, rest)) if first == tag => Ok(Reader { rest }),
            Some((&first, _)) => Err(DecodeError::new(format!(
                "expected message {:?}, got {:?}",
                tag as char, first as char
            ))),
            None => Err(DecodeError::new("empty payload")),
        }
    }

    /// 取 `n` 个字节。示例：剩 3 字节时 `take(4)` -> `Err(truncated)`。
    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        if self.rest.len() < n {
            return Err(DecodeError::new("truncated payload"));
        }
        let (head, rest) = self.rest.split_at(n);
        self.rest = rest;
        Ok(head)
    }

    /// 取定长数组。示例：`array::<4>()` -> 下 4 个字节。
    fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        Ok(self.take(N)?.try_into().expect("take returns N bytes"))
    }

    /// 示例：`[1]` -> `1`。
    pub fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.array::<1>()?[0])
    }

    /// 示例：`[1, 0, 0, 0]` -> `1`。
    pub fn u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    /// 示例：8 字节小端 1 -> `1`。
    pub fn u64(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    /// 示例：16 字节小端 1 -> `1`。
    pub fn u128(&mut self) -> Result<u128, DecodeError> {
        Ok(u128::from_le_bytes(self.array()?))
    }

    /// 示例：`1.5f32` 的小端位 -> `1.5`。
    pub fn f32(&mut self) -> Result<f32, DecodeError> {
        Ok(f32::from_le_bytes(self.array()?))
    }

    /// 示例：`1.5f64` 的小端位 -> `1.5`。
    pub fn f64(&mut self) -> Result<f64, DecodeError> {
        Ok(f64::from_le_bytes(self.array()?))
    }

    /// 元素个数：一个 `u32`，不超过剩余字节数（每个元素至少一个字节），坏计数不会预分配巨量内存。
    /// 示例：剩 10 字节、计数 3 -> `3`；计数 1000 -> `Err`。
    pub fn count(&mut self) -> Result<usize, DecodeError> {
        let count = self.u32()? as usize;
        if count > self.rest.len() {
            return Err(DecodeError::new("element count exceeds payload"));
        }
        Ok(count)
    }

    /// 长度前缀的字节串（借用载荷）。示例：`[2, 0, 0, 0, b'a', b'b']` -> `b"ab"`。
    pub fn bytes(&mut self) -> Result<&'a [u8], DecodeError> {
        let len = self.u32()? as usize;
        self.take(len)
    }

    /// UTF-8 字符串。示例：`[2, 0, 0, 0, b'a', b'b']` -> `"ab"`；非法 UTF-8 -> `Err`。
    pub fn string(&mut self) -> Result<String, DecodeError> {
        let bytes = self.bytes()?;
        String::from_utf8(bytes.to_vec()).map_err(|_| DecodeError::new("invalid UTF-8"))
    }

    /// 载荷必须读完。示例：还剩 1 字节 -> `Err(trailing bytes)`。
    pub fn end(self) -> Result<(), DecodeError> {
        if self.rest.is_empty() {
            Ok(())
        } else {
            Err(DecodeError::new("trailing bytes"))
        }
    }
}
