use super::*;

fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "gsdv-local-image-test-{name}-{}",
        std::process::id()
    ))
}

fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]));
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .expect("encode png");
    out
}

/// Finish a decode in the core store and follow it in the texture table, as the image effects do.
fn finish(
    ctx: &egui::Context,
    store: &mut LocalImageStore,
    textures: &mut LocalImageTextures,
    path: PathBuf,
    result: Result<DecodedLocalImage, String>,
) {
    let finished = store.finish(path.clone(), result);
    for evicted in &finished.evicted {
        textures.remove(evicted);
    }
    match store.ready(&path) {
        Some(decoded) => textures.upload(ctx, path, decoded),
        None => textures.remove(&path),
    }
}

fn decoded(path: &str) -> DecodedLocalImage {
    DecodedLocalImage {
        path: PathBuf::from(path),
        width: 1,
        height: 1,
        rgba: Arc::new(vec![0, 0, 0, 255]),
        stamp: (None, 4),
    }
}

#[cfg(unix)]
#[test]
fn decode_rejects_dev_zero_instead_of_reading_forever() {
    let error = decode(PathBuf::from("/dev/zero")).expect_err("device rejected");
    assert!(error.contains("Not a regular file"), "{error}");
    assert!(crate::workspace::chart_image::load(Path::new("/dev/zero")).is_err());
}

#[cfg(unix)]
#[test]
fn decode_rejects_fifo_without_blocking() {
    let path = temp_path("fifo");
    let _ = std::fs::remove_file(&path);
    let c_path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).expect("cstr");
    // SAFETY: 有效的 C 字符串路径。
    assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
    let (tx, rx) = std::sync::mpsc::channel();
    let probe = path.clone();
    std::thread::spawn(move || {
        let _ = tx.send(decode(probe).is_err());
    });
    let rejected = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("decode must not block on a FIFO");
    let _ = std::fs::remove_file(&path);
    assert!(rejected);
}

#[test]
fn bounded_read_rejects_files_over_the_limit() {
    let path = temp_path("big");
    std::fs::write(&path, vec![0_u8; 64]).expect("write");
    assert!(read_regular_file_bounded(&path, 63).is_err());
    assert_eq!(
        read_regular_file_bounded(&path, 64).expect("fits").0.len(),
        64
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn overwritten_image_is_redecoded_on_refresh() {
    let path = temp_path("overwrite.png");
    std::fs::write(&path, png_bytes(2, 2)).expect("write");
    let first = decode(path.clone()).expect("decode");
    assert!(decode_if_changed(path.clone(), first.stamp).is_none());
    std::fs::write(&path, png_bytes(3, 5)).expect("overwrite");
    let second = decode_if_changed(path.clone(), first.stamp)
        .expect("stamp changed")
        .expect("decode");
    assert_eq!((second.width, second.height), (3, 5));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn refresh_revalidates_ready_images_and_loads_missing_ones() {
    let ctx = egui::Context::default();
    let mut store = LocalImageStore::default();
    assert_eq!(store.begin_refresh(Path::new("/a.png")), ImageRefresh::Load);
    assert_eq!(
        store.begin_refresh(Path::new("/a.png")),
        ImageRefresh::Pending
    );
    let mut textures = LocalImageTextures::default();
    finish(
        &ctx,
        &mut store,
        &mut textures,
        PathBuf::from("/a.png"),
        Ok(decoded("/a.png")),
    );
    assert_eq!(
        store.begin_refresh(Path::new("/a.png")),
        ImageRefresh::Revalidate((None, 4))
    );
}

#[test]
fn cache_evicts_least_recently_used_over_cap_and_release_drops_entry() {
    let ctx = egui::Context::default();
    let mut store = LocalImageStore::default();
    let mut textures = LocalImageTextures::default();
    for index in 0..MAX_CACHED_IMAGES {
        let path = format!("/img-{index}.png");
        finish(
            &ctx,
            &mut store,
            &mut textures,
            PathBuf::from(&path),
            Ok(decoded(&path)),
        );
    }
    // 访问最旧的一张，它不应被淘汰。
    let view = LocalImages {
        store: &store,
        textures: &textures,
    };
    assert!(view.image_ref(Path::new("/img-0.png")).is_some());
    finish(
        &ctx,
        &mut store,
        &mut textures,
        PathBuf::from("/new.png"),
        Ok(decoded("/new.png")),
    );
    assert_eq!(store.len(), MAX_CACHED_IMAGES);
    assert!(store.contains(Path::new("/img-0.png")));
    assert!(!store.contains(Path::new("/img-1.png")));
    assert!(store.release(Path::new("/new.png")));
    assert!(!store.contains(Path::new("/new.png")));
}
