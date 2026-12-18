//! Bounded provider transcript reads: the shared tail reader.

use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

/// Bytes read from the end of a transcript for prompt lookups.
pub const TAIL_BYTES: u64 = 1024 * 1024;

/// Read at most `limit` bytes from the end of a file; the first line may be partial.
/// Example: a 3 MB rollout with limit 1 MB -> its last 1 MB.
pub async fn tail(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let mut file = tokio::fs::File::open(path).await.ok()?;
    let end = file.seek(std::io::SeekFrom::End(0)).await.ok()?;
    let start = end.saturating_sub(limit);
    file.seek(std::io::SeekFrom::Start(start)).await.ok()?;
    let mut bytes = Vec::new();
    file.take(end - start).read_to_end(&mut bytes).await.ok()?;
    Some(bytes)
}
