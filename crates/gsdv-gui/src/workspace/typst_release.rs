//! Typst 组件的发布：放在哪（GitHub Release `gsdv-typst-p<protocol_version>`）、哪个文件属于本机（目标三元组）、
//! 怎么确认它是我们发布的（`manifest.json` 的 Ed25519 签名 [`PUBLIC_KEY`]，再按清单核对归档的 SHA-256）。
//!
//! 清单（CI `.github/workflows/gsdv-typst-release.yml` 生成并签名）：
//! `{"protocol_version": 1, "typst_version": "0.15.1",
//!   "assets": {"aarch64-apple-darwin": {"file": "gsdv-typst-aarch64-apple-darwin.tar.gz", "sha256": "…", "size": 123}}}`，
//! `manifest.json.sig` 是对 `manifest.json` 原始字节的 64 字节 Ed25519 签名。

use ring::signature::{ED25519, UnparsedPublicKey};
use typst_protocol::PROTOCOL_VERSION;

/// 发布 Typst 组件的 Ed25519 公钥（私钥只在 CI 的 secret `GSDV_TYPST_SIGNING_KEY` 里）。
/// 换钥匙只改这里。
pub(crate) const PUBLIC_KEY: [u8; 32] = [
    0x97, 0x13, 0x6c, 0x6b, 0xfc, 0x47, 0x1a, 0xa9, 0xb0, 0x68, 0xf3, 0xe5, 0x72, 0x4c, 0xca, 0xea,
    0xfd, 0x84, 0x6c, 0xad, 0x63, 0xb5, 0x3a, 0xb1, 0xaf, 0xf4, 0x93, 0x65, 0x2a, 0x10, 0xbc, 0xa4,
];

/// 覆盖下载地址的环境变量（测试、开发用本地服务器）。设了它，隔离运行（`GSDV_STORE_PATH`）也会联网。
pub(crate) const BASE_ENV: &str = "GSDV_TYPST_DOWNLOAD_BASE";

/// 覆盖公钥的环境变量（十六进制 32 字节）：只在 [`BASE_ENV`] 也设了时生效，测试用自己的钥匙签假发布。
pub(crate) const KEY_ENV: &str = "GSDV_TYPST_PUBLIC_KEY";

/// 清单的最大字节数（解析前拒绝更大的响应）。
pub(crate) const MAX_MANIFEST_BYTES: usize = 64 << 10;

/// 本机要的归档：文件名、SHA-256、字节数。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asset {
    /// 发布里的文件名。示例：`gsdv-typst-aarch64-apple-darwin.tar.gz`。
    pub(crate) file: String,
    /// 归档的 SHA-256。
    pub(crate) sha256: [u8; 32],
    /// 归档的字节数。
    pub(crate) size: u64,
}

/// 默认下载地址：GitHub Release 的下载目录。示例：协议 1 ->
/// `https://github.com/maxiloEmmmm/gsdv/releases/download/gsdv-typst-p1`。
pub(crate) fn default_base() -> String {
    format!("https://github.com/maxiloEmmmm/gsdv/releases/download/gsdv-typst-p{PROTOCOL_VERSION}")
}

/// 本机的目标三元组（清单里 `assets` 的键）；不发布的平台 `None`。
/// 示例：Apple Silicon 上的 macOS -> `Some("aarch64-apple-darwin")`。
pub(crate) fn target() -> Option<&'static str> {
    match (std::env::consts::ARCH, std::env::consts::OS) {
        ("aarch64", "macos") => Some("aarch64-apple-darwin"),
        ("x86_64", "macos") => Some("x86_64-apple-darwin"),
        ("x86_64", "linux") => Some("x86_64-unknown-linux-gnu"),
        ("aarch64", "linux") => Some("aarch64-unknown-linux-gnu"),
        ("x86_64", "windows") => Some("x86_64-pc-windows-msvc"),
        _ => None,
    }
}

/// 信任的公钥：[`KEY_ENV`]（只在 [`BASE_ENV`] 也设了时），否则 [`PUBLIC_KEY`]。
/// 示例：两个变量都没设 -> `PUBLIC_KEY`；`KEY_ENV` 不是 64 位十六进制 -> `Err`。
pub(crate) fn trusted_key() -> Result<[u8; 32], String> {
    if std::env::var_os(BASE_ENV).is_none() {
        return Ok(PUBLIC_KEY);
    }
    match std::env::var(KEY_ENV) {
        Ok(hex) => parse_hex32(hex.trim()).ok_or_else(|| format!("{KEY_ENV} is not 32 hex bytes")),
        Err(_) => Ok(PUBLIC_KEY),
    }
}

/// 验签并读出本机的归档：签名不对、协议版本不同、没有本机的文件、字段缺失时 `Err(一行原因)`。
/// 示例：CI 签的清单、Apple Silicon -> `Ok(Asset { file: "gsdv-typst-aarch64-apple-darwin.tar.gz", .. })`；
/// 改过一个字节的清单 -> `Err("manifest signature does not verify")`。
pub(crate) fn verify_manifest(
    manifest: &[u8],
    signature: &[u8],
    key: &[u8; 32],
    target: &str,
) -> Result<Asset, String> {
    UnparsedPublicKey::new(&ED25519, key)
        .verify(manifest, signature)
        .map_err(|_| "manifest signature does not verify".to_string())?;
    let json: serde_json::Value = serde_json::from_slice(manifest)
        .map_err(|error| format!("manifest is not JSON: {error}"))?;
    let protocol = json["protocol_version"].as_u64();
    if protocol != Some(u64::from(PROTOCOL_VERSION)) {
        return Err(format!(
            "manifest is for protocol {protocol:?}, gsdv needs {PROTOCOL_VERSION}"
        ));
    }
    let asset = &json["assets"][target];
    let file = asset["file"]
        .as_str()
        .ok_or_else(|| format!("the release has no build for {target}"))?;
    // 文件名只能是一个路径段：拼进 URL 与临时目录时不会跳出去。
    if file.is_empty() || file.contains(['/', '\\']) || file.starts_with('.') {
        return Err(format!("bad asset file name {file:?}"));
    }
    let sha256 = asset["sha256"]
        .as_str()
        .and_then(parse_hex32)
        .ok_or("manifest asset has no valid sha256")?;
    let size = asset["size"].as_u64().ok_or("manifest asset has no size")?;
    Ok(Asset {
        file: file.to_string(),
        sha256,
        size,
    })
}

/// 已验过签的清单（装好的组件目录里那份）里 `target` 归档的 SHA-256；读不出来时 `None`。
/// 示例：装着的清单、`aarch64-apple-darwin` -> `Some(那个归档的摘要)`。
pub(crate) fn asset_sha256(manifest: &[u8], target: &str) -> Option<[u8; 32]> {
    let json: serde_json::Value = serde_json::from_slice(manifest).ok()?;
    parse_hex32(json["assets"][target]["sha256"].as_str()?)
}

/// 64 位十六进制 -> 32 字节。示例：`"00" * 32` -> `Some([0; 32])`；长度不对 -> `None`。
pub(crate) fn parse_hex32(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (byte, pair) in out.iter_mut().zip(hex.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}
