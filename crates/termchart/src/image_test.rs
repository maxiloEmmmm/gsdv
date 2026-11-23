use super::*;
use crate::color::Rgb;

/// 3×2 RGBA（zlib 固定 Huffman 块）：第一行红、绿、半透明蓝；第二行三种颜色，中间全透明。
const RGBA_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAMAAAACCAYAAACddGYaAAAAH0lEQVR42mP4z8DwHwwZ/jcwcInI/dcwsmFwC4j6DwB97gk8WRwaJAAAAABJRU5ErkJggg==";
/// 48×48 灰度（动态 Huffman 块）：像素 = [0, 0, 0, 255, 128][(x² + y) % 5]。
const GRAY_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAADAAAAAwCAAAAAByaaZbAAAAMklEQVR42u3PwQ0AIAzDQI+ezQNsQP6uKn+jAxKGsF/fL7kjmUK7BNGiRYsWLVq06P8cZ2Wi3PNZ8gYAAAAASUVORK5CYII=";
/// 4×1 调色板，2 位深，tRNS 让下标 0 透明。
const PALETTE_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAABAgMAAACEUudeAAAADFBMVEUAAAD/AAAA/wAAAP+bwBPcAAAAAXRSTlMAQObYZgAAAApJREFUeNpjkAYAAB0AHCN8j6wAAAAASUVORK5CYII=";

fn png(b64: &str) -> (u32, u32, Vec<u8>) {
    decode_png(&base64_decode(b64).unwrap()).expect("PNG")
}

#[test]
fn png_decoder_reads_rgba_with_fixed_huffman() {
    let (w, h, px) = png(RGBA_PNG);
    assert_eq!((w, h), (3, 2));
    assert_eq!(&px[0..4], &[255, 0, 0, 255]);
    assert_eq!(&px[8..12], &[0, 0, 255, 128]);
    assert_eq!(&px[16..20], &[40, 50, 60, 0]);
}

#[test]
fn png_decoder_handles_dynamic_huffman_blocks() {
    let (w, h, px) = png(GRAY_PNG);
    assert_eq!((w, h), (48, 48));
    let expect = |x: usize, y: usize| [0u8, 0, 0, 255, 128][(x * x + y) % 5];
    for (x, y) in [(0, 0), (3, 7), (47, 47), (20, 33)] {
        let i = (y * 48 + x) * 4;
        assert_eq!(px[i], expect(x, y), "({x}, {y})");
        assert_eq!(px[i + 3], 255);
    }
}

#[test]
fn png_decoder_expands_low_bit_palettes_with_transparency() {
    let (w, _, px) = png(PALETTE_PNG);
    assert_eq!(w, 4);
    assert_eq!(px[3], 0, "下标 0 透明");
    assert_eq!(&px[4..8], &[255, 0, 0, 255]);
    assert_eq!(&px[12..16], &[0, 0, 255, 255]);
}

#[test]
fn data_urls_decode_base64_and_percent_encoding() {
    let url = format!("data:image/png;base64,{RGBA_PNG}");
    let bytes = decode_data_url(&url).unwrap();
    assert_eq!(Format::sniff(&bytes), Format::Png);
    assert_eq!(decode_data_url("data:text/plain,a%20b").unwrap(), b"a b");
    assert!(!needs_host(&url));
    assert!(needs_host("https://example.com/a.png"));
}

#[test]
fn store_decodes_data_urls_in_the_background() {
    let store = ImageStore::default();
    let url = format!("data:image/png;base64,{RGBA_PNG}");
    let first = store.get(&url);
    if first.is_none() {
        assert!(store.pending());
    }
    assert!(store.wait_idle(std::time::Duration::from_secs(5)));
    assert!(!store.pending());
    let img = store.get(&url).expect("data URI 后台解码完成");
    assert_eq!((img.width, img.height), (3, 2));
    assert!(store.get("https://example.com/missing.png").is_none());
}

/// LSB-first bit writer for hand-built DEFLATE streams.
struct BitWriter {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl BitWriter {
    fn bits(&mut self, v: u32, n: u32) {
        self.acc |= u64::from(v) << self.n;
        self.n += n;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }

    /// Huffman codes are stored MSB first.
    fn code(&mut self, code: u32, len: u32) {
        let rev = code.reverse_bits() >> (32 - len);
        self.bits(rev, len);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.n > 0 {
            self.out.push(self.acc as u8);
        }
        self.out
    }
}

/// zlib stream that inflates to about `copies × 258` zero bytes (fixed Huffman).
fn zlib_bomb(copies: usize) -> Vec<u8> {
    let mut w = BitWriter {
        out: vec![0x78, 0x01],
        acc: 0,
        n: 0,
    };
    w.bits(1, 1); // last block
    w.bits(1, 2); // fixed Huffman
    w.code(0b0011_0000, 8); // literal 0
    for _ in 0..copies {
        w.code(0b1100_0101, 8); // length 258 (code 285)
        w.code(0, 5); // distance 1
    }
    w.code(0, 7); // end of block
    w.finish()
}

fn png_with(width: u32, height: u32, idat: &[u8]) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], body: &[u8]| {
        png.extend_from_slice(&(body.len() as u32).to_be_bytes());
        png.extend_from_slice(kind);
        png.extend_from_slice(body);
        png.extend_from_slice(&[0, 0, 0, 0]);
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 0, 0, 0, 0]); // 8-bit gray
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", idat);
    chunk(b"IEND", &[]);
    png
}

#[test]
fn png_zip_bomb_and_huge_dimensions_are_rejected() {
    let started = std::time::Instant::now();
    // 1×1 gray needs 2 bytes of filtered data; the stream inflates to ~100 MB.
    let bomb = png_with(1, 1, &zlib_bomb(400_000));
    assert!(decode_png(&bomb).is_err());
    // A sane image whose stream is exactly right still decodes.
    let ok = png_with(258, 1, &zlib_bomb(1));
    assert_eq!(decode_png(&ok).map(|(w, h, _)| (w, h)).ok(), Some((258, 1)));
    // 16384² passes the per-side check but is 268M pixels.
    let huge = png_with(16384, 16384, &zlib_bomb(1));
    assert!(decode_png(&huge).is_err());
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn area_sampling_averages_opaque_pixels() {
    let img = LoadedImage::from_bytes(base64_decode(RGBA_PNG).unwrap()).unwrap();
    // 整张图的平均：透明像素不参与颜色。
    let (c, a) = img.sample_area(0.0, 0.0, 1.0, 1.0).unwrap();
    assert!(a > 0.6 && a < 0.9, "{a}");
    assert_ne!(c, Rgb(0, 0, 0));
    assert_eq!(img.pixel(0, 0), Some((Rgb(255, 0, 0), 1.0)));
}

#[test]
fn rgba_images_validate_their_length() {
    assert!(LoadedImage::from_rgba(2, 2, vec![0; 16]).is_ok());
    assert!(LoadedImage::from_rgba(2, 2, vec![0; 15]).is_err());
}
