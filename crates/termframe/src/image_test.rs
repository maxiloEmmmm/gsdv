use super::*;

/// 验证 2x2 图片缩放为一行两格，透明像素合成到背景。
#[test]
fn halfblocks_scale_and_blend_alpha() {
    let rgba = [
        255, 0, 0, 255, 0, 255, 0, 255, // 第一行：红、绿
        0, 0, 255, 255, 0, 0, 0, 0, // 第二行：蓝、透明
    ];
    let mut lines = vec![Line::default(); 3];
    let rows = draw_halfblocks(
        &mut lines,
        Rect::new(1, 0, 10, 3),
        RgbaImage {
            width: 2,
            height: 2,
            rgba: &rgba,
        },
        Rgb(10, 20, 30),
    );
    assert_eq!(rows, 1);
    let overlay = &lines[0].overlays[0];
    assert_eq!((overlay.x, overlay.width), (1, 2));
    assert!(
        overlay
            .text
            .contains("\x1b[38;2;255;0;0m\x1b[48;2;0;0;255m▀")
    );
    assert!(
        overlay
            .text
            .contains("\x1b[38;2;0;255;0m\x1b[48;2;10;20;30m▀")
    );
}

#[test]
fn base64_matches_rfc4648_vectors() {
    assert_eq!(base64(b""), "");
    assert_eq!(base64(b"f"), "Zg==");
    assert_eq!(base64(b"fo"), "Zm8=");
    assert_eq!(base64(b"foobar"), "Zm9vYmFy");
}

#[test]
fn protocol_detection_prefers_kitty_then_iterm_then_sixel() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |k: &str| pairs.iter().find(|p| p.0 == k).map(|p| p.1.to_string())
    };
    assert_eq!(
        ImageProtocol::detect(true, false, env(&[("TERM", "xterm-kitty")])),
        ImageProtocol::Kitty
    );
    assert_eq!(
        ImageProtocol::detect(true, false, env(&[("TERM_PROGRAM", "iTerm.app")])),
        ImageProtocol::Iterm2
    );
    assert_eq!(
        ImageProtocol::detect(true, false, env(&[])),
        ImageProtocol::Sixel
    );
    assert_eq!(
        ImageProtocol::detect(false, false, env(&[])),
        ImageProtocol::Halfblocks
    );
    assert_eq!(
        ImageProtocol::detect(true, true, env(&[("TERM", "xterm-kitty")])),
        ImageProtocol::Halfblocks
    );
}

#[test]
fn kitty_transmission_is_chunked_and_placement_keeps_cursor() {
    let png = vec![7u8; 5000];
    let t = kitty_transmit_png(3, &png);
    assert!(t.starts_with("\x1b_Ga=t,f=100,i=3,q=2,m=1;"));
    assert_eq!(
        t.matches("\x1b\\").count(),
        base64(&png).len().div_ceil(4096)
    );
    assert!(t.contains("\x1b_Gm=0;"));
    assert_eq!(
        kitty_place(3, 1, 10, 4),
        "\x1b_Ga=p,i=3,p=1,c=10,r=4,C=1,q=2\x1b\\"
    );
}

#[test]
fn png_encoder_writes_valid_signature_and_chunks() {
    let rgba = [255u8, 0, 0, 255, 0, 255, 0, 128];
    let png = png_encode(RgbaImage {
        width: 2,
        height: 1,
        rgba: &rgba,
    });
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(&png[12..16], b"IHDR");
    assert!(png.ends_with(&[0xae, 0x42, 0x60, 0x82]), "IEND 的 CRC");
}

#[test]
fn sixel_skips_transparent_pixels_and_run_length_encodes() {
    let mut rgba = vec![0u8; 8 * 6 * 4];
    for px in rgba.chunks_exact_mut(4).take(8) {
        px.copy_from_slice(&[255, 0, 0, 255]);
    }
    let s = sixel(RgbaImage {
        width: 8,
        height: 6,
        rgba: &rgba,
    });
    assert!(s.starts_with("\x1bP0;1;0q\"1;1;8;6"));
    assert!(s.contains("!8@"), "第一行 8 个红像素：{s:?}");
    assert!(s.ends_with("\x1b\\"));
}
