use super::*;

/// 测试用临时目录（结束时删除）；只有 Unix 的权限与链接测试用它。
#[cfg(unix)]
struct TestDir(PathBuf);

#[cfg(unix)]
impl TestDir {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let path = std::env::temp_dir().join(format!(
            "gsdv-hook-test-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("mkdir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(unix)]
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
#[test]
fn private_dir_is_created_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let root = TestDir::new("created");
    let dir = root.path().join("gsdv-test");
    ensure_private_dir(&dir).expect("create");
    let mode = std::fs::metadata(&dir).expect("meta").permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[cfg(unix)]
#[test]
fn private_dir_tightens_loose_permissions_of_own_dir() {
    use std::os::unix::fs::PermissionsExt;
    let root = TestDir::new("loose");
    let dir = root.path().join("loose");
    std::fs::create_dir(&dir).expect("mkdir");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).expect("chmod");
    ensure_private_dir(&dir).expect("own dir accepted");
    let mode = std::fs::metadata(&dir).expect("meta").permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[cfg(unix)]
#[test]
fn private_dir_rejects_symlink_planted_in_its_place() {
    let root = TestDir::new("symlink");
    let target = root.path().join("attacker");
    std::fs::create_dir(&target).expect("mkdir");
    let dir = root.path().join("gsdv-1000");
    std::os::unix::fs::symlink(&target, &dir).expect("symlink");
    assert!(ensure_private_dir(&dir).is_err());
}

#[cfg(unix)]
#[test]
fn private_file_does_not_follow_planted_symlink() {
    let root = TestDir::new("file");
    let victim = root.path().join("victim");
    std::fs::write(&victim, b"keep").expect("write");
    let link = root.path().join("panel-image.img");
    std::os::unix::fs::symlink(&victim, &link).expect("symlink");
    assert!(create_private_file(&link).is_err());
    assert_eq!(std::fs::read(&victim).expect("read"), b"keep");
}

#[cfg(unix)]
#[test]
fn socket_dir_is_per_user_not_shared_tmp_gsdv() {
    let dir = app_hook_socket_dir();
    assert_ne!(dir, std::env::temp_dir().join("gsdv"));
    assert!(helix_hook_config_path().starts_with(&dir));
}

#[cfg(unix)]
#[test]
fn peer_check_accepts_same_user_socket() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let (a, _b) = tokio::net::UnixStream::pair().expect("pair");
        assert!(peer_is_same_user(&a));
    });
}

#[test]
fn path_prefix_puts_shim_first_without_duplicates() {
    let joined = path_with_prefix(
        Path::new("/shim"),
        Some(std::ffi::OsStr::new("/usr/bin:/shim:/bin")),
    )
    .unwrap();
    assert_eq!(joined, "/shim:/usr/bin:/bin");
    assert_eq!(path_with_prefix(Path::new("/shim"), None).unwrap(), "/shim");
}

#[cfg(unix)]
#[test]
fn shim_dir_links_gsdv_to_the_current_executable() {
    let dir = gsdv_shim_dir().expect("shim dir");
    let target = std::fs::read_link(dir.join("gsdv")).expect("link");
    assert_eq!(target, std::env::current_exe().unwrap());
}

#[cfg(unix)]
#[test]
fn peer_check_accepts_client_that_already_closed() {
    // unix socket 路径有长度上限：放在 /tmp 下。
    let path = PathBuf::from(format!("/tmp/gsdv-peer-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let listener = tokio::net::UnixListener::bind(&path).expect("bind");
        {
            let mut client = std::os::unix::net::UnixStream::connect(&path).expect("connect");
            client.write_all(b"frame").expect("write");
        }
        let (stream, _) = listener.accept().await.expect("accept");
        eprintln!("peer_cred = {:?}", stream.peer_cred());
        assert!(peer_is_same_user(&stream));
    });
    let _ = std::fs::remove_file(&path);
}

#[cfg(unix)]
#[test]
fn peer_with_another_uid_is_rejected() {
    assert!(!peer_uid_allowed(Some(4242), 501));
    assert!(peer_uid_allowed(Some(501), 501));
    assert!(peer_uid_allowed(None, 501));
}

#[cfg(unix)]
#[test]
fn stale_socket_sweep_removes_only_dead_pid_sockets() {
    // Unix socket 路径有长度上限（macOS 104 字节），用短的 /tmp 路径。
    let dir = TestDir(PathBuf::from(format!(
        "/tmp/gsdv-sweep-{}",
        std::process::id()
    )));
    std::fs::create_dir_all(&dir.0).unwrap();
    let bind = |name: &str| std::os::unix::net::UnixListener::bind(dir.0.join(name)).unwrap();
    let _dead = bind("111.sock");
    let _alive = bind("222.sock");
    let _other = bind("helix.sock");
    std::fs::write(dir.0.join("333.sock"), "not a socket").unwrap();
    let removed = sweep_stale_sockets_with(&dir.0, |pid| pid == 222);
    assert_eq!(removed, 1);
    assert!(!dir.0.join("111.sock").exists());
    assert!(dir.0.join("222.sock").exists());
    assert!(dir.0.join("helix.sock").exists());
    assert!(dir.0.join("333.sock").exists());
}

#[cfg(unix)]
#[test]
fn own_process_counts_as_alive() {
    assert!(pid_is_alive(std::process::id()));
}
