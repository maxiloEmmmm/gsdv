//! 帧：4 字节小端长度加载荷。这里是阻塞 IO 版本（侧车的 stdin / stdout、测试）；gsdv 一侧用 tokio
//! 按同样的格式读写（长度前缀 + [`crate::MAX_FRAME_BYTES`] 上限）。

use crate::MAX_FRAME_BYTES;
use std::io::{self, Read, Write};

/// 写一帧并 flush。示例：`write_frame(&mut out, b"Qabc")` -> `[4, 0, 0, 0, b'Q', b'a', b'b', b'c']`。
pub fn write_frame(out: &mut impl Write, payload: &[u8]) -> io::Result<()> {
    let len = u32::try_from(payload.len())
        .ok()
        .filter(|len| *len as usize <= MAX_FRAME_BYTES)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "frame too large"))?;
    out.write_all(&len.to_le_bytes())?;
    out.write_all(payload)?;
    out.flush()
}

/// 读一帧；对方在帧边界关闭时 `Ok(None)`。长度超过 [`MAX_FRAME_BYTES`] 时报错。
/// 示例：`[4, 0, 0, 0, b'Q', ..]` -> `Some(b"Q...")`；空流 -> `None`。
pub fn read_frame(input: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    match input.read_exact(&mut len) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let len = frame_len(len)?;
    let mut payload = vec![0u8; len];
    input.read_exact(&mut payload)?;
    Ok(Some(payload))
}

/// 长度前缀 -> 载荷长度，超过上限时报错。示例：`[4, 0, 0, 0]` -> `4`。
pub fn frame_len(prefix: [u8; 4]) -> io::Result<usize> {
    let len = u32::from_le_bytes(prefix) as usize;
    if len > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("frame of {len} bytes exceeds the {MAX_FRAME_BYTES} byte limit"),
        ));
    }
    Ok(len)
}
