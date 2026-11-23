# gsdv-patched egui-wgpu 0.37.0

This is egui-wgpu 0.37.0 from crates.io, vendored through `[patch.crates-io]` in gsdv's root
`Cargo.toml`. The main change is a "backdrop" (same-frame post-process) hook used by gsdv's
black-hole lens (`src/gui/gravity_lens.rs`):

- `CallbackTrait::reads_backdrop()` (default `false`).
- `BackdropTexture` (inserted into `callback_resources` before `prepare` when needed).
- `Renderer::first_backdrop_callback` and `Renderer::render_range` (`render` delegates to it).
- `winit::Painter::paint_and_update_textures`: when a frame contains a backdrop callback, all
  primitives before it are rendered into an offscreen texture (same size/format as the target),
  then a second pass on the real target is cleared and continues from that callback; the
  callback samples the backdrop and must write every pixel. Frames without such a callback take
  the original single-pass path, and free the offscreen texture (`destroy`) and the
  `BackdropTexture` resource left from an earlier frame.
- `Renderer::msaa_samples()` (so paint callbacks that build their own pipelines can match the pass).

To upgrade egui: copy the new egui-wgpu release here and re-apply these changes
(`git log -p -- vendor/egui-wgpu` shows them), or drop the patch if upstream gains an equivalent.

---

# egui-wgpu

[![Latest version](https://img.shields.io/crates/v/egui-wgpu.svg)](https://crates.io/crates/egui-wgpu)
[![Documentation](https://docs.rs/egui-wgpu/badge.svg)](https://docs.rs/egui-wgpu)
![MIT](https://img.shields.io/badge/license-MIT-blue.svg)
![Apache](https://img.shields.io/badge/license-Apache-blue.svg)

This crates provides bindings between [`egui`](https://github.com/emilk/egui) and [wgpu](https://crates.io/crates/wgpu).

This was originally hosted at https://github.com/hasenbanck/egui_wgpu_backend
