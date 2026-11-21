# 常见场景的做法

两个完整可运行的例子在 `examples/`，它们的数据解析代码在 `examples/support/`，同一份代码也被 `tests/scenarios.rs` 用来做验收测试。

所有场景遵循同一个结构（与 gsdv / uiloop 的事件规则一致）：

```text
后台线程（读 stdin / 跑命令 / 网络）──事件──▶ 处理函数：只改数据（push_rows / set_data），请求重绘
                                          渲染：chart.render(w, h, &state, now) → adapter::draw → present
输入线程（crossterm）──事件──▶ 处理函数：chart.handle(&state, input) → state.apply(action)，有变化就请求重绘
```

处理函数里不做阻塞 IO；`prepare` 很重时（大数据的统计变换）可以在后台线程调用 `Chart::prepare_spec(&spec, &registry)`，把结果作为事件送回，再 `chart.set_prepared(Arc::new(p))`。

## 1. 实时多流折线（例：iperf3 `--json-stream`）

需求：每秒一个区间，每个并发流（`-P N`）一条线，只看最近 60 秒，悬停看同一时刻各流的值。

spec（与 G2 写法一致，数据由程序追加）：

```json
{
  "type": "line",
  "encode": {"x": "t", "y": "mbps", "color": "stream"},
  "scale": {"y": {"zero": true}},
  "axis": {"x": {"title": "seconds"}, "y": {"title": "Mbit/s"}},
  "interaction": {"wheelZoom": true}
}
```

要点：

```rust
let mut chart = Chart::new(Opt::from_json(&spec));
chart.set_x_window("t", Some(60.0));            // 只保留 t 在最近 60 秒内的行

// 处理函数收到一行 iperf3 输出时：
for s in iperf3::parse_line(&line, true) {      // 每个流一条样本（另加 SUM）
    chart.push_row([("t", Value::Num(s.t)), ("stream", Value::from(s.stream)), ("mbps", Value::Num(s.mbps))]);
}
ctx.mark_render_dirty();
```

- `color: "stream"` 让每个流自动成为一条线并出现在图例里；颜色在整个运行期间保持不变（`Chart` 默认记住类别顺序）。
- 点很多时折线自动做 M4 降采样，开销与宽度成正比，与点数无关。
- 悬停：`chart.handle(&state, Input::Move(x, y))`，tooltip 显示该时刻所有流的值并画十字线。
- 运行：`iperf3 -c <host> -P 4 -t 120 --json-stream | cargo run -p termchart --features termframe --example iperf3_live`；没有 iperf3 时加 `--demo`。

同样的做法适用于任何"按时间追加、按某字段分组"的数据：CPU 各核占用、各接口流量、各服务延迟。

## 2. 实时 Top N 柱状图（例：进程 CPU Top 20）

需求：每秒刷新一次，按值排序只显示前 20，排名变化时柱子平滑换位，同一进程颜色不变。

spec：汇总、排序、取前 N 都写在 spec 里，程序每次只整体替换数据：

```json
{
  "type": "interval",
  "encode": {"x": "name", "y": "cpu", "color": "name"},
  "transform": [
    {"type": "groupX", "y": "sum"},
    {"type": "sortX", "by": "y", "reverse": true, "slice": 20}
  ],
  "coordinate": {"transform": [{"type": "transpose"}]},
  "labels": [{"text": "cpu", "formatter": ".1f"}],
  "legend": false,
  "animate": {"update": {"duration": 350}}
}
```

```rust
let mut chart = Chart::new(Opt::from_json(&spec));
chart.set_animate_updates(true);                   // 数据更新时播放 morph 动画

// 处理函数收到一次快照：
chart.set_data(Table::from_rows(rows.iter().map(|(name, cpu)| [("name", Value::from(name.as_str())), ("cpu", Value::Num(*cpu))])));
ctx.mark_render_dirty();

// 渲染之后：动画进行中就继续要帧
if let Some(next) = chart.next_frame(Instant::now()) {
    ctx.wake_at(next);
    ctx.mark_render_dirty();
}
```

- `groupX` 把同名进程汇总；`sortX` 的 `slice: 20` 只保留前 20。
- 柱子按 key（这里是进程名）在新旧两次布局之间插值，排名变化时会平滑移动到新位置，长度平滑变化。
- 颜色稳定：类别第一次出现时分配颜色，之后不再变化（`chart.set_stable_colors(false)` 关闭）。
- 采样命令（`ps`）在后台线程执行，处理函数只替换数据。
- 运行：`cargo run -p termchart --features termframe --example top_live`（`--demo` 用模拟数据）。

## 3. 嵌入别的 TUI

图表只是一个返回字符格的函数：

```rust
let raster = chart.render(w, h, &state, now);
termchart::adapter::draw(raster, &mut frame, x, y);  // termframe
// 或者自己逐格读取：raster.cell(x, y) / raster.row_ansi(y, depth, &mut out)
```

鼠标坐标要换成相对图表左上角的坐标再交给 `chart.handle`（`adapter::input(&event, x, y)` 已经处理好）。
