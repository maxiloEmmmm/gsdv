//! 交互状态：归宿主所有的普通数据。控制器产生 [`Action`]，宿主在事件处理函数里 `apply`，
//! 然后请求重绘（符合 uiloop 的"处理函数只改状态"规则）。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 图表的交互状态。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartState {
    /// 指针所在格（悬停）。
    pub pointer: Option<(u16, u16)>,
    /// tooltip 是否锁定（点击锁定）。
    pub locked: bool,
    /// 高亮（active）的图元 key；非空时其余图元变暗（inactive）。
    pub active: HashSet<Arc<str>>,
    /// 选中（selected）的图元 key；非空时其余图元变暗（unselected）。
    pub selected: HashSet<Arc<str>>,
    /// 图例过滤隐藏的值：（视图下标，比例尺 key）→ 值。
    pub hidden: HashMap<(usize, Arc<str>), HashSet<Arc<str>>>,
    /// 图例高亮的值：（视图下标，比例尺 key）→ 值。
    pub legend_active: HashMap<(usize, Arc<str>), Arc<str>>,
    /// 每个视图的 x 视口（归一化 0..1 的区间，缩放平移、slider、brushX 过滤）。
    pub viewport_x: HashMap<usize, (f64, f64)>,
    /// 每个视图的 y 视口。
    pub viewport_y: HashMap<usize, (f64, f64)>,
    /// 正在拖动的框选（起点、终点，格坐标）。
    pub brush: Option<((u16, u16), (u16, u16))>,
    /// 键盘焦点所在图元 key。
    pub focus: Option<Arc<str>>,
    /// 动画：开始时刻与时长；`None` 表示没有进行中的动画。
    pub animation: Option<(Instant, Duration)>,
    /// elementHoverScale：指针下被放大强调的图元 key（不让其他图元变暗）。
    pub hover: HashSet<Arc<str>>,
    /// elementPointMove：正在拖动的点（预览，松开时发出 [`Action::PointMoved`]）。
    pub point_move: Option<PointMove>,
    /// chartIndex：（视图下标，x 数据值）；折线按该 x 处的值归一化（影响布局）。
    pub chart_index: Option<(usize, f64)>,
    /// fisheye：（视图下标，焦点 x，焦点 y），焦点是绘图区内的归一化位置（影响布局）。
    pub fisheye: Option<(usize, f64, f64)>,
    /// cartesian3D：每个视图拖动累计的相机旋转（方位角、仰角，度），叠加在 spec 的相机上。
    pub rotation: HashMap<usize, (f64, f64)>,
    /// cartesian3D：正在拖动旋转的视图与上一次指针位置。
    pub orbit: Option<(usize, u16, u16)>,
    /// 区域高亮（像素后端的 brushHighlight）：（视图，局部像素矩形 `[x0, y0, x1, y1]`）。
    /// 外框中心落在矩形里的图元是 active，其余是 inactive（与 [`ChartState::active`] 并用），
    /// 不必把框里成千上万的 key 放进集合。终端后端不用它。
    pub active_region: Option<(usize, [f32; 4])>,
}

/// elementPointMove 拖动中的点：宿主在收到 [`Action::PointMoved`] 后自行修改数据。
#[derive(Debug, Clone, PartialEq)]
pub struct PointMove {
    /// 视图下标。
    pub view: usize,
    /// 图元 key。
    pub key: Arc<str>,
    /// 数据行。
    pub row: u32,
    /// 被修改的字段（y 通道的来源字段；没有字段时为 `y`）。
    pub field: Arc<str>,
    /// 原值（数据单位，已减去堆叠基线）。
    pub from: f64,
    /// 新值（数据单位，已减去堆叠基线）。
    pub value: f64,
    /// 拖动点所在格。
    pub cell: (u16, u16),
}

/// 交互动作。
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// 指针移动到某格（`None` 为离开）。
    Pointer(Option<(u16, u16)>),
    /// 设置高亮集合。
    SetActive(HashSet<Arc<str>>),
    /// 设置区域高亮（[`ChartState::active_region`]；`None` 清除）。
    SetActiveRegion(Option<(usize, [f32; 4])>),
    /// 切换选中。
    ToggleSelect(Arc<str>),
    /// 清空选中。
    ClearSelect,
    /// 图例项开关。
    ToggleLegend(usize, Arc<str>, Arc<str>),
    /// 图例项高亮（`None` 清除）。
    LegendActive(usize, Arc<str>, Option<Arc<str>>),
    /// 设置 x 视口。
    ViewportX(usize, Option<(f64, f64)>),
    /// 设置 y 视口。
    ViewportY(usize, Option<(f64, f64)>),
    /// 框选进行中。
    Brush(Option<((u16, u16), (u16, u16))>),
    /// 键盘焦点。
    Focus(Option<Arc<str>>),
    /// tooltip 锁定开关。
    Lock(bool),
    /// 开始动画。
    Animate(Instant, Duration),
    /// 业务事件（交给宿主转发）。
    Emit(String, Option<Arc<str>>),
    /// elementHoverScale：设置被放大强调的图元。
    Hover(HashSet<Arc<str>>),
    /// elementPointMove：拖动预览（`None` 结束）。
    PointMove(Option<PointMove>),
    /// elementPointMove 完成：业务事件，宿主据此修改数据（`apply` 不改状态）。
    PointMoved(PointMove),
    /// chartIndex：设置索引位置（`None` 恢复原图）。
    ChartIndex(Option<(usize, f64)>),
    /// fisheye：设置焦点（`None` 取消）。
    Fisheye(Option<(usize, f64, f64)>),
    /// cartesian3D：开始 / 继续（指针位置）/ 结束（`None`）拖动旋转。
    Orbit(Option<(usize, u16, u16)>),
    /// cartesian3D：相机旋转（视图、方位角增量、仰角增量，度）。
    Rotate3D(usize, f64, f64),
}

impl ChartState {
    /// 应用动作。返回是否改变了状态（不变时宿主无需重绘）。
    pub fn apply(&mut self, action: Action) -> bool {
        let before = self.clone();
        match action {
            Action::Pointer(p) => {
                if !self.locked {
                    self.pointer = p;
                }
            }
            Action::SetActive(set) => self.active = set,
            Action::SetActiveRegion(r) => self.active_region = r,
            Action::ToggleSelect(key) => {
                if !self.selected.remove(&key) {
                    self.selected.insert(key);
                }
            }
            Action::ClearSelect => self.selected.clear(),
            Action::ToggleLegend(view, scale, value) => {
                let set = self.hidden.entry((view, scale)).or_default();
                if !set.remove(&value) {
                    set.insert(value);
                }
            }
            Action::LegendActive(view, scale, value) => match value {
                Some(v) => {
                    self.legend_active.insert((view, scale), v);
                }
                None => {
                    self.legend_active.remove(&(view, scale));
                }
            },
            Action::ViewportX(view, range) => match range {
                Some(r) => {
                    self.viewport_x.insert(view, r);
                }
                None => {
                    self.viewport_x.remove(&view);
                }
            },
            Action::ViewportY(view, range) => match range {
                Some(r) => {
                    self.viewport_y.insert(view, r);
                }
                None => {
                    self.viewport_y.remove(&view);
                }
            },
            Action::Brush(b) => self.brush = b,
            Action::Focus(f) => self.focus = f,
            Action::Lock(l) => self.locked = l,
            Action::Animate(start, duration) => self.animation = Some((start, duration)),
            Action::Emit(..) | Action::PointMoved(_) => return false,
            Action::Hover(set) => self.hover = set,
            Action::PointMove(m) => self.point_move = m,
            Action::ChartIndex(c) => self.chart_index = c,
            Action::Fisheye(f) => self.fisheye = f,
            Action::Orbit(o) => self.orbit = o,
            Action::Rotate3D(view, yaw, pitch) => {
                let r = self.rotation.entry(view).or_insert((0.0, 0.0));
                r.0 = (r.0 + yaw).rem_euclid(360.0);
                r.1 = (r.1 + pitch).clamp(-89.0, 89.0);
            }
        }
        *self != before
    }

    /// 某个值是否被图例隐藏。
    pub fn is_hidden(&self, view: usize, scale: &Arc<str>, value: &str) -> bool {
        self.hidden
            .get(&(view, scale.clone()))
            .is_some_and(|s| s.contains(value))
    }

    /// 影响布局的部分（图例过滤、视口）的摘要，用于缓存判断。
    pub fn layout_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let mut hidden: Vec<String> = self
            .hidden
            .iter()
            .flat_map(|((v, s), set)| set.iter().map(move |x| format!("{v}/{s}/{x}")))
            .collect();
        hidden.sort();
        hidden.hash(&mut h);
        let mut vp: Vec<String> = self
            .viewport_x
            .iter()
            .chain(&self.viewport_y)
            .map(|(k, (a, b))| format!("{k}:{a}:{b}"))
            .collect();
        vp.sort();
        vp.hash(&mut h);
        // chartIndex 与 fisheye 改变比例尺或坐标系，需要重新布局。
        if let Some((v, x)) = self.chart_index {
            (v, x.to_bits()).hash(&mut h);
        }
        if let Some((v, x, y)) = self.fisheye {
            (v, x.to_bits(), y.to_bits()).hash(&mut h);
        }
        // 3D 相机旋转改变投影与图元的前后顺序。
        let mut rot: Vec<(usize, u64, u64)> = self
            .rotation
            .iter()
            .map(|(v, (a, b))| (*v, a.to_bits(), b.to_bits()))
            .collect();
        rot.sort_unstable();
        rot.hash(&mut h);
        h.finish()
    }
}
