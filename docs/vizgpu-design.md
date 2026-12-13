# vizgpu 设计：egui 画家共用的 GPU 原语

状态：第一轮（2026-12-01，三步：核心原语、层缓存预算与视图槽、模糊目标）。从 eguichart 的 GPU 后端（`docs/eguichart-gpu-design.md` §2～§3）抽出，eguichart
的行为逐字节不变（G2 画廊 CPU / GPU 各 429 张 PNG、G2 快照对照的分数与报告、离屏探针的帧都与抽取前相同）。

## 分层（用户决定 A）

```text
                vizshape（图形 IR）   vizcomp（组件）
                        │                  │
   画家：termdiagram（字符格）   eguidiagram（egui：mermaid，之后 G6）   eguichart（egui：G2 图表）
                                        │                                     │
                                        └────────────── vizgpu ───────────────┘
                                          （wgpu + egui-wgpu paint 回调）
```

规则：**vizgpu 不认识 G2 spec、图表或图**，只接受普通的实例与统一变量数据。图表 / 图的语义（哪个元素
画成哪种实例、颜料怎么从 spec 翻译、交互状态什么时候变、动画怎么配对）都在画家里。

## 模块与搬家记录

| vizgpu 模块 | 内容 | 来自 |
|---|---|---|
| `context` | `VizGpu`：device / queue / adapter 信息 / 目标格式 / 采样数、`new` / `from_render_state` / `headless`、`check_capabilities`、`adapter_rank`、device 丢失（`on_device_lost` / `is_lost`）、共用暂存带（`belt`、`BELT_CHUNK`）、共用纹理预算（`cache_budget`） | eguichart `gpu/mod.rs`（`ChartGpu` 的通用部分）、`state.rs` 的 `BELT_CHUNK` |
| `pipeline` | `PipelineKind`（Mesh、Points、PaintedPoints、Segments、Rects、Sectors、Trails、Glyphs、Shadows、Composite、Blur、Blit）、pipeline / bind group 布局缓存、`warm_up`、`FX_ATTRS`、`animatable`、`VIEW_WGSL`、着色点变体 | `gpu/mod.rs`、`anim.rs` 的 `FX_ATTRS` / `animatable` |
| `instance` | `PointInstance`、`SegmentInstance`、`RectInstance`、`SectorInstance`、`TrailInstance`、`GlyphVertex`、`ShadowInstance`、`CompositeInstance`、`BlurInstance`、`pack`、`point_shape` 形状号 | `scene.rs`、`effects.rs` |
| `view` | `ViewUniform`（32 B：屏幕 = translate + 局部 × scale）、`view_bind_group`、`ViewSlot` / `ViewSlots`（每帧按回调认领的视图槽，悬停覆盖层） | `gpu/mod.rs`、`scene.rs` |
| `paint` | 颜料表：记录表、图案图形表、渐变 LUT（按色标去重）、图片 / 字形图集（按行装箱）、上传成 group 1 | `paint.rs` 的存储与上传部分 |
| `state` | 交互状态的 buffer 格式：`inst` 字标志（`ID_MASK`、`GHOST`、`THIN`）、`StateStyle` / `SlotStyle` / `ElemInfo` / `StateGlobal`、`storage` / `bind` / `inst_buffer` / `null_bind_group` | `state.rs` 的格式部分 |
| `anim` | `anim_mix`（起点 / 终点实例按字插值、缓动 LUT、片元效果）与 `anim_paint`（按插值的包围盒重算颜料记录）两条计算 pipeline、`warm_up_anim` | `anim.rs` 的 pipeline 部分 |
| `cache` | `LayerCache` / `CacheSlot` / `CacheBudget`（层缓存纹理、按最近使用回收、这一帧和上一帧用过的不回收）、`Evictable`（画家登记的其他可回收纹理）、`LAYER_CACHE_BUDGET`、`cache_key` / `new_cache` | `scene.rs` |
| `effects` | `BlurTargets`（A / B 两张纹理的可分离模糊目标）、`blur` 两遍、`target_pass`、`shelf_pack` 装箱 | `effects.rs` 的纹理部分 |
| `offscreen` | `GpuMesh` / `upload_mesh`、`render_meshes`、`render_offscreen`（读回 RGBA8）、`clear_pass` | `gpu/mod.rs` |
| `shaders/*.wgsl` | 17 个着色器（视图、颜料、动画、状态、各图元、阴影、合成、模糊、贴图、两个计算着色器） | `gpu/*.wgsl` |

### 绑定约定

每条渲染 pipeline 的源文 = `view.wgsl` + `paint.wgsl` + （可动画的种类）`anim.wgsl` + `state.wgsl` + 图元自己的源文。

| 位置 | 内容 |
|---|---|
| group 0 | `ViewUniform` |
| group 1 | 颜料表（`PaintTable::upload` / `empty_paint_bind_group`）；Blit / Composite / Blur 是源纹理 + 采样器（`texture_layout`） |
| group 2 | 交互状态（`state::bind`；没有状态用 `state::null_bind_group`），只有可动画的种类有 |
| vertex buffer 0 | 实例（`instance`），网格与字形是顶点 |
| vertex buffer 1 | 动画变体（`pipeline_anim`）的 16 B 片元效果（`FX_ATTRS`） |

每个实例画一个 6 顶点的四边形：`draw(0..6, 0..n)`。

## 画家怎么用（eguidiagram 画 N 个节点 / 边）

```text
后台线程（布局完成后）:
  nodes: Vec<RectInstance>      ← 每个节点：min / max（局部坐标）、四角半径、填充 / 描边（pack(Color32)）、paint = 0
  edges: Vec<SegmentInstance>   ← 每段：a / b / prev / next、线宽、颜色、端头 flags
  markers: Vec<PointInstance>   ← 箭头以外的端点标记（point_shape::*）
  渐变填充时：PaintTable::lut_row / push_record → 实例的 paint = 记录号 + 1，再 upload → group 1
  buffer = device.create_buffer_init(cast_slice(&nodes), VERTEX)   （每种一个）
  gpu.warm_up()                                                    （第一次）

UI 线程每帧: 一个 egui_wgpu::Callback（画家自己的 CallbackTrait）
  prepare: views.claim(device, queue, frame, ViewUniform{translate = 平移, scale = 缩放}, false)
  paint:   set_pipeline(gpu.pipeline(Rects)); set_bind_group(0, views.binds(slot).0)
           set_bind_group(1, gpu.empty_paint_bind_group()); set_bind_group(2, state::null_bind_group(gpu))
           set_vertex_buffer(0, nodes); draw(0..6, 0..n_nodes)
           同样画 Segments、Points；文字仍走 egui 形状（或 Glyphs + 颜料图集）
```

平移 / 缩放只改 32 B 的视图；悬停高亮用 `state`（每个实例的 `inst` 字 = 元素号 + 1，`ElemInfo` / `SlotStyle`
给出 active / inactive 的样式，状态变化只写几个字）；节点很多时把一层画进 `cache::LayerCache`（与图表共用
`VizGpu::cache_budget`）。与图表共用一个设备：`ChartGpu::with_core(viz.clone())`，或 `chart_gpu.core().clone()`。

## 留在 eguichart 的部分与原因

| 留下的 | 原因 |
|---|---|
| `gpu/scene.rs` 的 `Compiler`（场景 IR → 实例 / 网格、合并层、线的连接与虚线、细矩形） | 输入是图表的 `SceneIr` / `Prim` / `Marker` 与 canvas 的细分（`TessSink`、`dash_path`），是"图表怎么画成实例"本身 |
| `GpuSceneData` / `GpuScene` / `ScenePaint`（场景运行时：层、层缓存的填充与贴图、效果组、悬停覆盖层、计时） | 与像素场、动画场景、效果图集、图表的状态元数据交织在一起（`draw_with` 按 `Draw` 枚举分派，`Draw::Field` / 效果合成 / 动画 pipeline 都在同一个循环里）。原语（层缓存、视图槽、预算、pipeline）已在 vizgpu，运行时本身等 eguidiagram 真正需要层缓存时再抽成通用的"保留场景"，避免为一个使用者设计接口 |
| `gpu/paint.rs` 的 `PaintTable::add` / `record` / `pattern` / `relative_key`、`anim_params`、`pattern_at` | 把 G2 颜料（`GpuFill`、termchart `Texture` / `Pattern`）翻译成记录；按纹理指针共用图案、效果图集按内容共用区域的键都是图表语义 |
| `gpu/state.rs` 的 `state_style`、`StateMeta`、`GpuState`（`sync` / `flush` / 热集合 / 缩放窗口） | 按 G2 的 `state.active / inactive / selected`、图例过滤、框选区域、slider 缩放写状态字；依赖 `Plan` / `ChartState` / `Opt` |
| `gpu/anim.rs` 的配对与上传（`AnimData`、`TextRun`、数字补间、`upload`） | G2 动画语义：enter / update / exit 配对、分组错开、pathIn、morph、文字补间。通用的插值着色器已在 vizgpu |
| `gpu/field.rs` 与 `field.wgsl` / `density_*.wgsl`（密度、heatmap） | 输入是图表的 `crate::field::Field`（G2 density / heatmap 的核、传递函数、色带），传递函数与 CPU 参照逐公式一致；不是"干净的通用"原语。它复用 vizgpu 的 `VIEW_WGSL`、视图布局与层缓存 |
| `gpu/effects.rs` 的 `FxAtlas` 与 `Compiler::effect`（阴影 / 透明组的分组、解析阴影 vs 离屏、区域共用、文字遮罩） | 按 G2 的 `shadowColor` / `shadowBlur` / 组 opacity 选画法；画图集内容要调 `GpuScene::draw_with`。纹理、模糊两遍、装箱、预算回收（`Evictable`）已在 vizgpu |
| `ChartGpu` | = `VizGpu` + 图表自己的缓存（像素场 pipeline、合并层开关），`Deref` 到 `VizGpu`，公共 API 不变 |

## 验证（每一步）

- 画廊：eguichart G2 画廊 CPU 429 张、GPU 429 张 PNG 与 master 逐字节相同（报告去掉耗时列后相同）。
- G2 快照对照：CPU / GPU 两个后端的分数行与全部输出文件相同（CPU tolerant mean 0.041、strict 0.277；GPU 0.040 / 0.275）。
- 测试：gpu_parity、animate、interact、paint_effects、gpu_robust、keyframes 等全部非关卡测试通过。
- 探针：r12（颜料、面积渐变、动画中的阴影）、r13（动画文字阴影、着色文字的交互状态）的 94 帧与 master 逐字节相同。
- 性能关卡：五个 release 关卡逐个单独运行，与 master 的二进制交替跑（机器上另有 agent 在编译，load 4～10）。perf_gates
  两边都过；scene / gpu / anim / interact 关卡在这个负载下 master 与新版都会偶发超时，数字同分布：1M 散点静止帧
  UI p50 3.2～3.5 µs（master 3.4～3.6 µs），GPU 静止帧 841～884 µs（master 831～892 µs）；120k morph 动画帧 UI p50
  16.5～16.7 µs（master 14.6～16.5 µs），GPU 17.1～17.5 ms（master 17.0～18.3 ms）；1M 散点悬停 UI p50 81～108 µs
  （master 100～103 µs）。每帧路径上唯一的新间接是 `Deref` 与预算里图集的 `dyn Evictable`（只在有效果图集时）。

## 第二轮：图示画家需要的三处扩展（G6 P4，2026-12-01）

图示（eguidiagram 的 GPU 画家，`docs/g6-design.md` §9）与图表的语义不同，加了三个只在图示设置的标志位；图表不设，
着色器结果不变（eguichart `gpu_parity` 14 项、`interact` 5 项照常通过）：

| 扩展 | 位置 | 作用 |
|---|---|---|
| 尺寸随视图缩放 | `ViewUniform::_pad` 的 bit2（`view::SIZE_SCALE`、`ViewUniform::scaled_sizes`；`view.wgsl` 的 `size_k`） | 点半径、矩形圆角与描边宽、线段线宽乘 `scale.x`：图的节点与线宽是内容尺寸，缩放中（新档位还没编译好）整幅图按 SDF 等比缩放 |
| 逐元素状态模式 | `StGlobal.flags` bit3（`state::G_PER_ELEMENT`），元素字节 `E_ACTIVE` / `E_SELECTED` / `E_HIDDEN` | 每个元素按自己的字节：隐藏 > 选中 > active > inactive > unselected（G6 一个元素选中时别的元素仍可悬停激活；图表是全局"有选中就只看选中"） |
| 整体平移槽 | `SlotStyle.zoom = 2`（`state::ZOOM_MOVE_ALL`） | 拖动：被拖的元素换进这个槽，`window` 平移它的所有实例，字形也跟着动（图表的缩放槽不移动字形） |

## 第三轮：示意图动画（2026-12-09）

示意图（eguidiagram：G6 网络图、mermaid 流程图 / 时序图）的过渡、边流动与节点循环动效。思路沿用 eguichart P6：后台把起点 /
终点各编译一次、按实例下标配对、每实例一条记录，UI 线程每帧只写时间、派发 `anim_mix`。新增的都是图示设置的标志位，
图表从不设，eguichart 的输出不变（`gpu_parity` 14 项、`interact` 5 项照常通过）。

| 扩展 | 位置 | 作用 |
|---|---|---|
| 着色器虚线 | `SegmentInstance::flags` bit6（`instance::segment_flags::DASH`）：`paint` 字是路径起点到 `a` 的长度 s0（f32 位），`flags >> 8` 是颜料表里的虚线记录（`paint::dash_record`：`[实长, 空长, 速度, 0]`）；`segments.wgsl` 的 `seg_dash` | 片元按 `(s0 + 沿线距离 − 速度 × 时间) mod 周期` 取覆盖（1 物理像素抗锯齿，平头）。点线边、虚线轮廓、边流动都是整条线段实例——实例数不随长度变（过渡两份编译结构一致），流动每帧只写时间。状态描边覆盖不清这个 `paint` 字 |
| 循环时间 | `StateGlobal::time`（原 `_pad`，f32 秒） | 虚线的流动时间；顶点阶段读出交给片元。随状态全局一起写（64 B，只在有流动时每帧变） |
| 循环插值 | `anim_mix.wgsl` 效果字 bit5 `fx::LOOP`、bit6 `fx::ALTERNATE`；窗口标志改按位判断（`fx_word & 16`，图表的取值 0～3、+16 与之前等价） | 进度 = `(时间 − 延迟) / 时长` 取小数（往返时按两倍周期折返）：呼吸光晕、涟漪环的起止实例按循环时间插值 |
| 画家用的出口 | `anim::MixParams`、`anim::word`（插值类型）、`anim::fx`、`LUT_SIZE`、`REC_FLOATS`、`ease_row`、`VizGpu::anim_mix_bind` | eguidiagram 的过渡与环、eguichart 的动画上传都直接用（格式只有 vizgpu 一个 owner） |

画家一侧（eguidiagram）：

```text
宿主换几何（Arc 不同，原因 Cause 默认 Data；拖动松开 Layout + 保持落点；折叠 / 展开 Collapse / Expand）
  后台（最新者胜，建好前继续画旧场景，过渡中再换则冻结在当前帧、从 snapshot 接着过渡）：
    tween(起点, 目标, 原因, 展平曲线)                         ← vizshape
    compile_with(tween.from, stable) / compile_with(tween.to, stable)   ← 同一份流动；runs 记每个图元的实例区间
    pair：每种实例数、每个图元的实例区间、元素号、绘制表一致 → 每实例记录 = 所属图元的 Track
          图元实例数不同 → 交叉淡化（起止图元各留一份、各自静止、一淡出一淡入）后重编；仍不行 → 这次过渡走 CPU
    upload：终点实例 buffer（VERTEX | STORAGE，也是 anim_mix 的输出）+ 起点、终点副本、记录、效果、LUT
    目标几何的静止场景（过渡结束后换上）
  UI 线程每帧：过渡帧写 6 份参数 + 一个计算 pass；静止帧（有流动 / 环）写 64 B 全局 + 环的派发；
    没有动画的静止帧什么都不写（next_frame = None，不约重绘）
```

结构稳定的编译（`CompileOpts::stable`）：折线不去重点、不丢零宽 / 透明的线段与点、细矩形不改画成线段、负尺寸的框画成
空框、曲线固定点数采样（`curve::sample_stable`）、退化末段照样出箭头。环（`pulse`）：圆节点是点实例，其他形状是外扩
的圆角矩形实例；环有自己的槽表（全是恒等样式，拖动槽与场景同步平移），选中 / 悬停不改环，拖动时跟着节点走。

### 验证（Intel Iris Plus / Metal）

- eguichart：`gpu_parity` 14 项、`interact` 5 项照常通过（新位只在图示里设）。
- 静止对照（`gpu_parity`，点线 / 虚线轮廓改为着色器虚线之后）：mermaid 715 张 平均 0.050%（之前 0.049%）、最差 0.771%（同前）；
  G6 174 张平均 0.068%，最差的 `ripple-circle` 3.7% 是 CPU 静止离屏不画环、GPU 静止场景画环，不是错配。
- 动画对照（`gpu_parity --anim 80`，每个语料前 80 张：首次 enter、节点平移、全部边流动；"差" = 某通道差 > 32 级的像素占比）：

| 语料 / 过渡 | t=0 GPU vs CPU | t=total/2 | t=total | t=0 vs 静止起点 | t=total vs 静止终点 | GPU 回退 / 交叉淡化 |
|---|---|---|---|---|---|---|
| mermaid enter | 0.000% | 平均 0.080%（最差 1.1%） | 0.031% | 0.000% | 0.154% | 0 / 0 |
| mermaid move | 0.031% | 0.720%（最差 4.6%） | 0.061% | 0.154% | 0.152% | 0 / 0 |
| mermaid 流动 | 0.109%（最差 0.57%） | | | | | 0 |
| G6 enter | 0.000% | 0.102% | 0.064% | 0.000% | 0.067% | 0 / 0 |
| G6 move | 0.064% | 0.262%（最差 2.9%） | 0.066% | 0.067% | 0.064% | 0 / 0 |
| G6 流动 | 0.106%（最差 0.61%） | | | | | 0 |

  过渡中途的差几乎都在文字边缘：CPU 在插值位置重新排版、字形落到像素格上，GPU 插值两端已取整的字形顶点（亚像素偏移）。
  端点与静止场景的差来自曲线展平：tween 先展平曲线再裁箭头，静止场景先裁控制点再采样（vizshape 侧已知，过渡结束换回
  静止场景时箭头附近可能轻跳）。
- 关卡（`eguidiagram/tests/gpu_perf_gates.rs`，release，机器空闲时）：5000 节点 / 10000 条全部流动的边 / 200 个呼吸或涟漪的节点，
  静止帧 UI（`show_graph`）p50 51 µs、回调 prepare（写时间、环的参数、一个计算 pass）p50 63 µs、GPU 帧 6.1 ms；
  拖动松开后的全图 Layout 过渡：后台 267 ms（tween 19 ms + 两份结构稳定的编译 102 ms + 上传 37 ms + 目标静止场景 42 ms，
  交叉淡化 0），过渡帧 UI p50 66 µs、prepare + 派发 p50 72 µs、GPU 帧 20 ms（14 万字形顶点也在插值）。原静止关卡 54 µs 照常通过。

### 有意偏离与已知限制

| 项 | 说明 |
|---|---|
| 过渡中不画呼吸 / 涟漪的环 | 环属于静止场景；过渡场景（起止两份编译）不带环，结束换回静止场景后接着循环（相位按全局循环时间，不跳） |
| 拖动保持只在当前显示的是静止几何时生效 | 过渡还没播完就拖动并松开，被拖的节点要等重排几何到达才到落点 |
| 结构对不上的元素交叉淡化 | 按图元交叉淡化（起止各留一份静止的图元），不是整次过渡回退；重编后仍不一致才整次走 CPU（语料里 0 次） |
| 拖动保持期间连着的边仍在旧位置 | 同 P4：边不实时改道，重排几何到达后边按过渡改道 |
| 大图过渡的 GPU 时间 | 集显上 5000 / 10000 规模约 20 ms / 帧（字形顶点占大头）；UI 线程不受影响 |
