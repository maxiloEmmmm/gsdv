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

- `render::draw_window(geom, theme, origin, size, &Fx)`：只画视口（外接框不碰视口的图元跳过），与整张画完再裁
  逐格相同；`Fx` 带过渡的逐图元透明度与循环动效的时刻。

## 动画

`anim::Animator` 是宿主每个图块持有的动画状态：目标几何 + 可选的进行中过渡 + 循环动效。

```rust
let mut a = Animator::new(geom, theme);           // 静态包装（画一次整张目标画布）
a.enter(now);                                     // 首次显示：motion.initial_enter 时播 enter
a.set_geometry(new, Cause::Data, now);            // 同一块重写；折叠 Collapse { target }、展开 Expand { target }
                                                  // （target = anim::role_of(几何, id)），重排 Layout
let mut out = a.paint(now, &view, viewport, header_rows(a.target()), &opts); // 代替 view::paint
interact::decorate(&mut out, gb.offset(), a.target(), &gb.state);           // 交互上色按目标几何
loop_.wake_at(a.next_frame(now, visible));        // None = 不再唤醒；不可见时总是 None
```

- 浏览与交互在过渡中都按目标几何：`GraphBrowse::new(a.grid(), a.target(), ..)`、`Browse::apply(a.grid(), ..)`。
- 大图把建过渡放后台：`tween(&a.current(t), &new, cause, anim::TERM_TWEEN)` → `a.set_tween(new, tw, now)`。
- 透明度（`fx`）：颜色向主题背景混合（没给背景按 `#1e1e1e`）；框线 / 线 / 底色 alpha < 0.15 不画；文字 alpha < 0.5
  不画（交叉淡化的新旧文字同一时刻只显示一份），默认前景色的文字 alpha < 0.85 加弱化属性。位置按格取整。
- 边流动（`flow`）：沿路径的格子弧长相位 `(s - speed·t) mod (on + off) < on` 画线，其余格子画暗色 `·`
  （只画在空格上，交叉的线不断）；盲文斜线的空段不点点；箭头与接框的 `┬` 总画。速度单位格 / 秒，正数从起点流向终点。
- 呼吸（`pulse`）：边框颜色在原色与光晕色之间往返，相位过半换粗线 `┏━┓`。涟漪：节点外一圈虚线框 `╭┄╮` 向外扩、
  按 `1 - 相位` 淡出，只画在空格上；终端只画 `min(rings, max(1, round(spread) - 1))` 个环，让空出的一格向外走。
- 时钟：`vizcomp::anim_clock`（过渡 16 ms、循环 33 ms 一帧，实际帧率由 uiloop 上限决定）；循环相位用进程级
  `loop_ms`，所有图同相。

```sh
cd crates/termdiagram && cargo test     # 字符格绘制（框线合并、箭头、宽字符续格）、过渡首尾帧、流动周期、循环动效
cargo run --release --example graph_tui # 图交互探针：每步一帧文字快照（~/.cache/gsdv-work/g6-p4/shots/tui）
cargo run --release --example anim_tui  # 动画帧：过渡中途、流动、呼吸 / 涟漪（~/.cache/gsdv-work/anim/tui）
cargo test --release --test perf_anim -- --nocapture  # 5000 节点 / 10000 边，120×40 视口的过渡帧与流动帧耗时
```

MIT OR Apache-2.0。
