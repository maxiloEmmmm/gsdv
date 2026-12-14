//! Typst 组件在本机的位置与安装：`~/.gsdv/components/typst/<protocol_version>/`（[`install_dir`]）里有
//! `gsdv-typst` 与验过签的 `manifest.json`（[`MARKER`]）就算装好。
//!
//! [`install`]：下载清单与签名（`typst_release::verify_manifest` 验签、取本机归档），流式下载归档（边下边算
//! SHA-256、限制字节数、报进度），核对后在 blocking 池解包到同一目录下的临时目录，补上可执行位，最后一次
//! `rename` 换到位（别的进程看到的要么是旧目录、要么是完整的新目录）。全部网络与文件 IO 是 tokio 异步的；
//! 只有解包（gzip + tar，同步库）在 blocking 池上。归档里的扩展属性不恢复（`tar` 不开 `xattr`），自己下载的
//! 文件也没有 macOS 的隔离属性。

use crate::workspace::typst_release::{Asset, MAX_MANIFEST_BYTES, verify_manifest};
use ring::digest::{Context, SHA256};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use typst_protocol::PROTOCOL_VERSION;

/// 装好的组件目录里的验签清单（有它才算装好）。
pub(crate) const MARKER: &str = "manifest.json";

/// 侧车可执行文件的文件名（不含扩展名）。
const BIN_NAME: &str = "gsdv-typst";

/// 建连接的上限。
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// 两次收到数据之间的上限（下载卡住时报错重试）。
const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// 这个协议版本的组件目录；进程没有 gsdv 主目录（测试没开 home store）时 `None`。
/// 示例：协议 1 -> `Some(~/.gsdv/components/typst/1)`。
pub(crate) fn install_dir() -> Option<PathBuf> {
    let home = crate::workspace::data::home_gsdv_dir()?;
    Some(
        home.join("components")
            .join("typst")
            .join(PROTOCOL_VERSION.to_string()),
    )
}

/// 组件目录里的可执行文件。示例：`/c/typst/1` -> `/c/typst/1/gsdv-typst`（Windows 加 `.exe`）。
pub(crate) fn binary_in(dir: &Path) -> PathBuf {
    dir.join(format!("{BIN_NAME}{}", std::env::consts::EXE_SUFFIX))
}

/// 组件装好了没有：可执行文件与 [`MARKER`] 都在。示例：解包到一半被打断（没 rename）-> `false`。
pub(crate) async fn installed(dir: &Path) -> bool {
    let is_file = |path: PathBuf| async move {
        tokio::fs::metadata(path)
            .await
            .is_ok_and(|meta| meta.is_file())
    };
    is_file(binary_in(dir)).await && is_file(dir.join(MARKER)).await
}

/// 从 `base` 下载、验证并装到 `dir`（`dir` 的父目录下建临时目录，成功后 rename 到位，失败时清掉）。
/// `progress` 收到归档下载的百分比（变化时才调用）。
/// 示例：正常发布 -> `Ok(())`，`dir/gsdv-typst` 可执行；归档被改过 -> `Err("… sha256 does not match …")`。
pub(crate) async fn install(
    dir: &Path,
    base: &str,
    key: &[u8; 32],
    target: &str,
    progress: &(dyn Fn(u8) + Send + Sync),
) -> Result<(), String> {
    let parent = dir.parent().ok_or("component directory has no parent")?;
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    let staging = parent.join(format!(".staging-{}", std::process::id()));
    let _ = tokio::fs::remove_dir_all(&staging).await;
    let result = install_via(&staging, dir, base, key, target, progress).await;
    let _ = tokio::fs::remove_dir_all(&staging).await;
    result
}

/// [`install`] 的主体：全部中间文件都在 `staging` 里。示例：见 [`install`]。
async fn install_via(
    staging: &Path,
    dir: &Path,
    base: &str,
    key: &[u8; 32],
    target: &str,
    progress: &(dyn Fn(u8) + Send + Sync),
) -> Result<(), String> {
    // reqwest 用 rustls 的进程级默认 provider；只有这里用 TLS，装一次（已装时返回 Err，忽略）。
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .user_agent(concat!("gsdv/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| format!("HTTP client: {error}"))?;
    let base = base.trim_end_matches('/');
    let manifest = fetch_small(
        &client,
        &format!("{base}/manifest.json"),
        MAX_MANIFEST_BYTES,
    )
    .await?;
    let signature = fetch_small(&client, &format!("{base}/manifest.json.sig"), 1024).await?;
    let asset = verify_manifest(&manifest, &signature, key, target)?;
    tokio::fs::create_dir_all(staging)
        .await
        .map_err(|error| format!("cannot create {}: {error}", staging.display()))?;
    let archive = staging.join(&asset.file);
    download(
        &client,
        &format!("{base}/{}", asset.file),
        &archive,
        &asset,
        progress,
    )
    .await?;
    let unpacked = staging.join("unpacked");
    let into = unpacked.clone();
    gsdv_core::task::spawn_blocking(move || unpack(&archive, &into))
        .await
        .map_err(|error| format!("unpacking failed: {error}"))??;
    let binary = binary_in(&unpacked);
    let meta = tokio::fs::metadata(&binary)
        .await
        .map_err(|_| format!("the archive has no {}", binary.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file", binary.display()));
    }
    make_executable(&binary).await?;
    tokio::fs::write(unpacked.join(MARKER), &manifest)
        .await
        .map_err(|error| format!("cannot write the marker: {error}"))?;
    place(&unpacked, dir, staging).await
}

/// GET 一个小文件（清单、签名），超过 `limit` 字节时报错。示例：`manifest.json` -> 它的字节。
async fn fetch_small(client: &reqwest::Client, url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let mut response = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| format!("GET {url}: {error}"))?;
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| format!("GET {url}: {error}"))?
    {
        body.extend_from_slice(&chunk);
        if body.len() > limit {
            return Err(format!("GET {url}: larger than {limit} bytes"));
        }
    }
    Ok(body)
}

/// 流式下载归档到 `path`：边下边算 SHA-256，字节数超过清单时中止，结束后核对字节数与摘要；
/// 百分比变化时调用 `progress`。示例：20 MB 归档 -> `progress(0..=100)`，`Ok(())`。
async fn download(
    client: &reqwest::Client,
    url: &str,
    path: &Path,
    asset: &Asset,
    progress: &(dyn Fn(u8) + Send + Sync),
) -> Result<(), String> {
    let failed = |error: &dyn std::fmt::Display| format!("GET {url}: {error}");
    let mut response = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| failed(&error))?;
    let mut file = tokio::fs::File::create(path)
        .await
        .map_err(|error| format!("cannot create {}: {error}", path.display()))?;
    let mut digest = Context::new(&SHA256);
    let (mut received, mut shown) = (0u64, None);
    while let Some(chunk) = response.chunk().await.map_err(|error| failed(&error))? {
        received += chunk.len() as u64;
        if received > asset.size {
            return Err(failed(&"more bytes than the manifest says"));
        }
        digest.update(&chunk);
        file.write_all(&chunk)
            .await
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        let percent = (received * 100 / asset.size.max(1)) as u8;
        if shown != Some(percent) {
            shown = Some(percent);
            progress(percent);
        }
    }
    file.flush()
        .await
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    if received != asset.size {
        return Err(failed(&format!(
            "{received} bytes, the manifest says {}",
            asset.size
        )));
    }
    if digest.finish().as_ref() != asset.sha256 {
        return Err(format!(
            "{}: sha256 does not match the signed manifest",
            asset.file
        ));
    }
    Ok(())
}

/// 解包 `.tar.gz` 到 `into`（blocking 池上）。`tar` 拒绝跳出目标目录的条目，不恢复扩展属性。
/// 示例：`gsdv-typst-…tar.gz` -> `into/gsdv-typst`、`into/THIRD_PARTY.md`。
fn unpack(archive: &Path, into: &Path) -> Result<(), String> {
    let file = std::fs::File::open(archive)
        .map_err(|error| format!("cannot open {}: {error}", archive.display()))?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(std::io::BufReader::new(file)));
    tar.unpack(into)
        .map_err(|error| format!("cannot unpack {}: {error}", archive.display()))
}

/// 给可执行文件加上 `rwxr-xr-x`（Unix；Windows 什么都不做）。示例：解包出的 `0644` -> `0755`。
async fn make_executable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
            .await
            .map_err(|error| format!("cannot make {} executable: {error}", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// 把解包好的 `unpacked` 换到 `dir`：已有的（坏的、旧的）先挪进 `staging` 再 rename 新的进来。
/// 另一个 gsdv 同时装好了（rename 失败但 `dir` 已经完整）也算成功。
/// 示例：`dir` 不存在 -> 一次 rename。
async fn place(unpacked: &Path, dir: &Path, staging: &Path) -> Result<(), String> {
    if tokio::fs::metadata(dir).await.is_ok() {
        let _ = tokio::fs::rename(dir, staging.join("replaced")).await;
    }
    match tokio::fs::rename(unpacked, dir).await {
        Ok(()) => Ok(()),
        Err(_) if installed(dir).await => Ok(()),
        Err(error) => Err(format!(
            "cannot move the component into {}: {error}",
            dir.display()
        )),
    }
}
