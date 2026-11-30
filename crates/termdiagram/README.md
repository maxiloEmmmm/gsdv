# termdiagram

vizshape 几何 IR 的终端后端：把 `Geometry`（字符格单位）画成字符格（框线字符、箭头、配色），
不认识 mermaid 或图模型。依赖 `vizshape` 与 `unicode-width`。

```rust
let grid = termdiagram::render::draw(&geom, &termdiagram::render::Theme::default());
print!("{}", grid.to_ansi());                       // 或 to_plain()
let (w, h) = termdiagram::render::grid_size(&geom); // 需要的列数 / 行数
```

- `CellMetrics`：字符格文字度量（Unicode 显示宽度、行高 1、坐标取整），实现 `vizshape::metrics::Metrics`；
  布局用 `diagram::metrics::CellLayout::comfortable(&CellMetrics)` 排出整数坐标的几何。
- 按宽度收紧间距 / 折行的排版（`TermDiagram`）在 `diagram::term`（feature `term`），因为它要调用图布局。

```sh
cd crates/termdiagram && cargo test     # 字符格绘制（框线合并、箭头、宽字符续格）
```

MIT OR Apache-2.0。
