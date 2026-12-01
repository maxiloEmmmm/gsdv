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

- `view`：浏览（方向键 / 拖动平移、小地图、时序图冻结表头）。
- `interact`：终端里的 G6 交互（`docs/g6-design.md` §9.7）：`GraphBrowse::apply` 把单击 / 悬停 / Tab / 空格 / `c` / Esc
  映射成 `vizcomp::graph` 事件（命中用 `vizcomp::graph_index`），`decorate` 按状态给视口上色（选中加粗铺底、active
  强调色、inactive 弱化、光标下划线）；折叠交给宿主重新排版。终端里不拖元素。

```sh
cd crates/termdiagram && cargo test     # 字符格绘制（框线合并、箭头、宽字符续格）
cargo run --release --example graph_tui # 图交互探针：每步一帧文字快照（~/.cache/gsdv-work/g6-p4/shots/tui）
```

MIT OR Apache-2.0。
