//! Tests for the bounded Markdown read and data-URL write used by Live Panels.
use super::*;
#[cfg(unix)]
use crate::hook;
use std::fs;

fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
    let path =
        std::env::temp_dir().join(format!("gsdv-app-panel-test-{name}-{}", std::process::id()));
    fs::write(&path, bytes).expect("write");
    path
}

#[test]
fn md_file_read_is_bounded_to_max_bytes() {
    let path = temp_file("big.md", "line\n".repeat(1000).as_bytes());
    let text = read_md_file_bounded(&path, 64).expect("read");
    assert!(text.len() <= 64);
    assert!(text.starts_with("line\n"));
    let _ = fs::remove_file(&path);
}

#[test]
fn non_utf8_md_file_is_decoded_lossily_instead_of_staying_loading() {
    let path = temp_file("latin1.md", b"# caf\xe9\n");
    let text = read_md_file_bounded(&path, 1024).expect("read");
    assert!(text.starts_with("# caf"));
    let _ = fs::remove_file(&path);
}

#[test]
fn md_file_cut_inside_a_multibyte_char_drops_the_partial_char() {
    let path = temp_file("cjk.md", "中文".as_bytes());
    // 4 字节：第二个字只读到 1 字节。
    assert_eq!(read_md_file_bounded(&path, 4).expect("read"), "中");
    let _ = fs::remove_file(&path);
}

#[cfg(unix)]
#[test]
fn md_file_rejects_device_files() {
    assert!(read_md_file_bounded(Path::new("/dev/zero"), 1024).is_err());
}

#[cfg(unix)]
#[test]
fn data_url_write_refuses_planted_symlink() {
    let dir = std::env::temp_dir().join(format!("gsdv-app-panel-test-dir-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    hook::ensure_private_dir(&dir).expect("dir");
    let victim = dir.join("victim");
    fs::write(&victim, b"keep").expect("write");
    let link = dir.join("panel-image-0.img");
    std::os::unix::fs::symlink(&victim, &link).expect("symlink");
    assert!(write_data_url("data:image/png;base64,AAAA", &link).is_err());
    assert_eq!(fs::read(&victim).expect("read"), b"keep");
    let _ = fs::remove_dir_all(&dir);
}
