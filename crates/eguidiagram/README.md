# eguidiagram

vizshape 几何 IR 的 egui 后端：真实形状轮廓（菱形、圆柱、六边形……）、曲线边（`basis` 等）、箭头、
mermaid 默认配色，不认识 mermaid 或图模型。依赖 `vizshape` 与 `egui`。

```rust
let geom = diagram::egui::layout(&mermaid::parse(src)?, Some(ui.ctx()), &eguidiagram::Style::mermaid())?;
let tf = eguidiagram::Transform { origin: ui.min_rect().min, scale: 1.0 };
eguidiagram::paint(ui.painter(), &geom, tf, &eguidiagram::Style::mermaid());
```

- `EguiMetrics`：egui 字形测量，实现 `vizshape::metrics::Metrics`（没有上下文时按字号估算）。
- `outline`：形状轮廓，`clip_edges` 把边端点从外接矩形裁到轮廓上。
- feature `offscreen`：`offscreen::Offscreen` 跑一帧 egui、软件光栅出 PNG；`compare` 打与 mermaid 参考图的
  结构 / 像素分（`examples/compare.rs`，参考图见 `crates/mermaid/tools/mermaid-ref`）。

```sh
cd crates/eguidiagram
cargo test --features offscreen
cargo run --release --features offscreen --example compare -- --corpus <dir> --refs <dir> --out /tmp/compare
```

MIT OR Apache-2.0。
