//! Typst 组件在本机的位置与安装：`~/.gsdv/components/typst/<protocol_version>/`（[`install_dir`]）里有
//! `gsdv-typst` 与验过签的 `manifest.json`（[`MARKER`]）就算装好。
//!
//! [`update`]：已装好时启动检查更新（同一协议版本下重新发布的修复版）：带校验头的条件请求，没变只花一个 304；
//! 本机归档的 SHA-256 变了才下载安装，旧的在原子替换前一直可用，正在跑的侧车下次启动时换上。
//!
//! [`install`]：下载清单与签名（`typst_release::verify_manifest` 验签、取本机归档），流式下载归档（边下边算
//! SHA-256、限制字节数、报进度），核对后在 blocking 池解包到同一目录下的临时目录，补上可执行位，最后一次
//! `rename` 换到位（别的进程看到的要么是旧目录、要么是完整的新目录）。全部网络与文件 IO 是 tokio 异步的；
//! 只有解包（gzip + tar，同步库）在 blocking 池上。归档里的扩展属性不恢复（`tar` 不开 `xattr`），自己下载的
//! 文件也没有 macOS 的隔离属性。

use crate::workspace::typst_release::{Asset, MAX_MANIFEST_BYTES, asset_sha256, verify_manifest};
use ring::digest::{Context, SHA256};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use typst_protocol::PROTOCOL_VERSION;

/// 装好的组件目录里的验签清单（有它才算装好；更新检查拿它的 SHA-256 比）。
pub(crate) const MARKER: &str = "manifest.json";

/// 装好的组件目录里记下的清单 HTTP 校验头（`etag: …` / `last-modified: …` 各一行），更新检查发条件请求。
pub(crate) const VALIDATORS: &str = "manifest.http";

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

/// 清单抓取的结果。
enum Fetched {
    /// 服务器说清单没变（304，带着上次记下的校验头请求时）。
    Unchanged,
    /// 新的清单、它的签名与这次响应的校验头（[`VALIDATORS`] 的内容）。
    Changed {
        /// `manifest.json` 原始字节（还没验签）。
        manifest: Vec<u8>,
        /// `manifest.json.sig`。
        signature: Vec<u8>,
        /// `etag: …` / `last-modified: …` 行。
        validators: String,
    },
}

/// 启动时更新检查的结果。
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Update {
    /// 清单没变（304），或变了但本机的归档没变。
    Unchanged,
    /// 装上了同一协议版本下重新发布的组件（正在跑的侧车下次启动时换上）。
    Installed,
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
    let client = client()?;
    let Fetched::Changed {
        manifest,
        signature,
        validators,
    } = fetch_manifest(&client, base, None).await?
    else {
        return Err("the server answered 304 to an unconditional request".into());
    };
    let asset = verify_manifest(&manifest, &signature, key, target)?;
    install_asset(&client, dir, base, &manifest, &validators, &asset, progress).await
}

/// 已装好的组件检查更新：带着上次的校验头（[`VALIDATORS`]）取清单，没变时服务器回 304，只花一个请求；
/// 变了就验签，本机归档的 SHA-256 与装着的清单不同才下载、验证、安装（原子替换，旧的在替换前一直可用）；
/// 只有校验头或别的平台变了时就地更新记下的清单与校验头。
/// 示例：同一协议下重新发布了本机的归档 -> `Ok(Installed)`；没变 -> `Ok(Unchanged)`；离线 -> `Err(..)`。
pub(crate) async fn update(
    dir: &Path,
    base: &str,
    key: &[u8; 32],
    target: &str,
) -> Result<Update, String> {
    let client = client()?;
    let known = tokio::fs::read_to_string(dir.join(VALIDATORS)).await.ok();
    let Fetched::Changed {
        manifest,
        signature,
        validators,
    } = fetch_manifest(&client, base, known.as_deref()).await?
    else {
        return Ok(Update::Unchanged);
    };
    let asset = verify_manifest(&manifest, &signature, key, target)?;
    let installed = tokio::fs::read(dir.join(MARKER))
        .await
        .ok()
        .and_then(|marker| asset_sha256(&marker, target));
    if installed == Some(asset.sha256) {
        replace_file(&dir.join(MARKER), &manifest).await?;
        replace_file(&dir.join(VALIDATORS), validators.as_bytes()).await?;
        return Ok(Update::Unchanged);
    }
    install_asset(&client, dir, base, &manifest, &validators, &asset, &|_| {}).await?;
    Ok(Update::Installed)
}

/// 下载用的 HTTP 客户端。示例：-> rustls（ring）+ 系统证书 + 系统代理的 `reqwest::Client`。
fn client() -> Result<reqwest::Client, String> {
    // reqwest 用 rustls 的进程级默认 provider；只有这里用 TLS，装一次（已装时返回 Err，忽略）。
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .user_agent(concat!("gsdv/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| format!("HTTP client: {error}"))
}

/// 取清单与签名；给了上次的校验头时发条件请求（`If-None-Match` / `If-Modified-Since`），304 时
/// [`Fetched::Unchanged`]（不取签名）。示例：没变 -> `Unchanged`；第一次 -> `Changed { .. }`。
async fn fetch_manifest(
    client: &reqwest::Client,
    base: &str,
    known: Option<&str>,
) -> Result<Fetched, String> {
    let base = base.trim_end_matches('/');
    let url = format!("{base}/manifest.json");
    let mut request = client.get(&url);
    for line in known.unwrap_or_default().lines() {
        if let Some(etag) = line.strip_prefix("etag: ") {
            request = request.header(reqwest::header::IF_NONE_MATCH, etag);
        } else if let Some(modified) = line.strip_prefix("last-modified: ") {
            request = request.header(reqwest::header::IF_MODIFIED_SINCE, modified);
        }
    }
    let response = request
        .send()
        .await
        .map_err(|error| format!("GET {url}: {error}"))?;
    if response.status() == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(Fetched::Unchanged);
    }
    let response = response
        .error_for_status()
        .map_err(|error| format!("GET {url}: {error}"))?;
    let mut validators = String::new();
    for (name, header) in [
        ("etag", reqwest::header::ETAG),
        ("last-modified", reqwest::header::LAST_MODIFIED),
    ] {
        if let Some(value) = response
            .headers()
            .get(header)
            .and_then(|value| value.to_str().ok())
        {
            validators.push_str(&format!("{name}: {value}\n"));
        }
    }
    let manifest = read_limited(response, &url, MAX_MANIFEST_BYTES).await?;
    let signature = fetch_small(client, &format!("{base}/manifest.json.sig"), 1024).await?;
    Ok(Fetched::Changed {
        manifest,
        signature,
        validators,
    })
}

/// 下载、核对、解包一个验过签的归档并换到 `dir`（临时目录在 `dir` 的父目录下，结束时清掉）；
/// 装好的目录里还有验签清单（[`MARKER`]）与校验头（[`VALIDATORS`]）。示例：见 [`install`]。
async fn install_asset(
    client: &reqwest::Client,
    dir: &Path,
    base: &str,
    manifest: &[u8],
    validators: &str,
    asset: &Asset,
    progress: &(dyn Fn(u8) + Send + Sync),
) -> Result<(), String> {
    let parent = dir.parent().ok_or("component directory has no parent")?;
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    let staging = parent.join(format!(".staging-{}", std::process::id()));
    let _ = tokio::fs::remove_dir_all(&staging).await;
    let result = async {
        tokio::fs::create_dir_all(&staging)
            .await
            .map_err(|error| format!("cannot create {}: {error}", staging.display()))?;
        let archive = staging.join(&asset.file);
        let url = format!("{}/{}", base.trim_end_matches('/'), asset.file);
        download(client, &url, &archive, asset, progress).await?;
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
        let write = |name: &str, bytes: Vec<u8>| {
            let path = unpacked.join(name);
            async move {
                tokio::fs::write(&path, bytes)
                    .await
                    .map_err(|error| format!("cannot write {}: {error}", path.display()))
            }
        };
        write(MARKER, manifest.to_vec()).await?;
        write(VALIDATORS, validators.as_bytes().to_vec()).await?;
        place(&unpacked, dir, &staging).await
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&staging).await;
    result
}

/// 原子地改写组件目录里的小文件（先写 `.tmp` 再 rename）。示例：新的校验头 -> `manifest.http`。
async fn replace_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temporary = path.with_extension("tmp");
    tokio::fs::write(&temporary, bytes)
        .await
        .map_err(|error| format!("cannot write {}: {error}", temporary.display()))?;
    tokio::fs::rename(&temporary, path)
        .await
        .map_err(|error| format!("cannot replace {}: {error}", path.display()))
}

/// GET 一个小文件（签名），超过 `limit` 字节时报错。示例：`manifest.json.sig` -> 64 字节。
async fn fetch_small(client: &reqwest::Client, url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let response = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| format!("GET {url}: {error}"))?;
    read_limited(response, url, limit).await
}

/// 读完响应体，超过 `limit` 字节时报错。示例：64 字节的签名、上限 1024 -> 那 64 字节。
async fn read_limited(
    mut response: reqwest::Response,
    url: &str,
    limit: usize,
) -> Result<Vec<u8>, String> {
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
