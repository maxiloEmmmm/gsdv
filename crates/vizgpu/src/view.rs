//! 每帧的视图变换：[`ViewUniform`]（group 0，32 B）把局部坐标换到屏幕：屏幕位置 = `translate` + 局部位置 × `scale`。
//! 平移 / 缩放 / 滚动只改这 32 B，实例 buffer 不动。

use crate::context::VizGpu;
use wgpu::util::DeviceExt;

/// 视图统一变量（`view.wgsl` 的 `View`，32 B）：屏幕位置 = `translate` + 局部位置 × `scale`。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ViewUniform {
    /// 渲染目标的逻辑尺寸。
    pub screen_points: [f32; 2],
    /// 每逻辑像素的物理像素数。
    pub ppp: f32,
    /// 对齐。
    pub _pad: f32,
    /// 平移（逻辑像素）。
    pub translate: [f32; 2],
    /// 缩放。
    pub scale: [f32; 2],
}

/// [`ViewUniform::_pad`] 的"尺寸随视图缩放"位（`view.wgsl` 的 `size_k`）：点半径、矩形圆角与描边宽、线段线宽乘
/// `scale[0]`。图示画家设（节点、线宽是内容尺寸）；图表不设（标记、线宽是屏幕尺寸）。低两位仍是绘制模式。
pub const SIZE_SCALE: f32 = 4.0;

impl ViewUniform {
    /// 同一视图，尺寸随视图缩放（`_pad` 加 [`SIZE_SCALE`]）。
    ///
    /// 例：`ViewUniform::identity([100.0, 50.0], 2.0).scaled_sizes()._pad` → `4.0`。
    pub fn scaled_sizes(mut self) -> ViewUniform {
        self._pad += SIZE_SCALE;
        self
    }

    /// 恒等变换（局部坐标就是屏幕坐标）。
    pub fn identity(screen_points: [f32; 2], ppp: f32) -> ViewUniform {
        ViewUniform {
            screen_points,
            ppp,
            _pad: 0.0,
            translate: [0.0; 2],
            scale: [1.0; 2],
        }
    }
}

impl VizGpu {
    /// 视图统一变量与 bind group（每个场景一个；每帧只需 `queue.write_buffer` 32 B）。
    pub fn view_bind_group(&self, view: ViewUniform) -> (wgpu::Buffer, wgpu::BindGroup) {
        let layout = {
            let mut p = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
            self.bind_group_layout(&mut p)
        };
        let buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("vizgpu view"),
                contents: bytemuck::bytes_of(&view),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vizgpu view"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        (buffer, bind_group)
    }
}

/// 一个视图统一变量槽：普通视图与悬停覆盖层的视图（覆盖层的 `_pad` = 2：shader 只画热集合；走层缓存的层贴图
/// 之后，把悬停的元素画在上面，悬停移动不重画整层）。
pub struct ViewSlot {
    /// 普通视图的统一变量。
    pub uniform: wgpu::Buffer,
    /// 普通视图的 bind group（group 0）。
    pub bind: wgpu::BindGroup,
    /// 覆盖层视图的统一变量。
    pub overlay_uniform: wgpu::Buffer,
    /// 覆盖层视图的 bind group。
    pub overlay_bind: wgpu::BindGroup,
    /// 最后写入的普通视图（相同时跳过写入）。
    pub last: Option<ViewUniform>,
    /// 最后写入的覆盖层视图。
    pub last_overlay: Option<ViewUniform>,
    /// 最后认领它的帧号（[`ViewSlots::claim`]）。
    pub frame: u64,
}

impl ViewSlot {
    /// 分配两个 32 B 的统一变量与它们的 bind group（内容待写）。
    ///
    /// 例：`ViewSlot::new(device, &gpu.view_layout())` → `last == None`、`frame == u64::MAX` 的槽。
    pub fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> ViewSlot {
        let make = || {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vizgpu view"),
                size: std::mem::size_of::<ViewUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vizgpu view"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });
            (buffer, bind)
        };
        let (uniform, bind) = make();
        let (overlay_uniform, overlay_bind) = make();
        ViewSlot {
            uniform,
            bind,
            overlay_uniform,
            overlay_bind,
            last: None,
            last_overlay: None,
            frame: u64::MAX,
        }
    }

    /// 写普通视图（值没变时跳过）。例：同一个 `view` 写两次 → 只有第一次 `write_buffer`。
    pub fn write(&mut self, queue: &wgpu::Queue, view: ViewUniform) {
        if self.last != Some(view) {
            queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&view));
            self.last = Some(view);
        }
    }

    /// 写覆盖层视图（`_pad` 置 2；值没变时跳过）。例：`write_overlay(q, v)` → 覆盖层只画热集合。
    pub fn write_overlay(&mut self, queue: &wgpu::Queue, mut view: ViewUniform) {
        view._pad = 2.0;
        if self.last_overlay != Some(view) {
            queue.write_buffer(&self.overlay_uniform, 0, bytemuck::bytes_of(&view));
            self.last_overlay = Some(view);
        }
    }
}

/// 一个场景最多的视图槽（超过时复用最后一个：同一场景一帧画在 8 个以上不同位置的极端情况，最后几个位置共用视图）。
pub const MAX_VIEW_SLOTS: usize = 8;

/// 一个场景的视图槽：同一帧里视图相同的 paint 回调共用一个槽，不同的各用一个（同一场景一帧画在两处时
/// 互不覆盖）。槽 0 在创建时分配。
pub struct ViewSlots {
    /// 视图的 bind group 布局（新槽用）。
    layout: wgpu::BindGroupLayout,
    /// 槽（至少一个）。
    slots: std::sync::Mutex<Vec<ViewSlot>>,
}

impl ViewSlots {
    /// 带一个槽的集合。例：`ViewSlots::new(device, gpu.view_layout())` → `len() == 1`。
    pub fn new(device: &wgpu::Device, layout: wgpu::BindGroupLayout) -> ViewSlots {
        let slots = std::sync::Mutex::new(vec![ViewSlot::new(device, &layout)]);
        ViewSlots { layout, slots }
    }

    /// 锁住槽列表。例：`lock()[0].last` → 槽 0 最后写入的视图。
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<ViewSlot>> {
        self.slots.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 写槽 0 的普通视图（值没变时跳过）。例：计时、离屏画一帧前 `write(queue, view)`。
    pub fn write(&self, queue: &wgpu::Queue, view: ViewUniform) {
        self.lock()[0].write(queue, view);
    }

    /// 写槽 0 的覆盖层视图。例：`write_overlay(queue, view)` → 槽 0 覆盖层的 `_pad == 2`。
    pub fn write_overlay(&self, queue: &wgpu::Queue, view: ViewUniform) {
        self.lock()[0].write_overlay(queue, view);
    }

    /// 槽 `slot` 的（普通，覆盖层）bind group（越界时取最后一个）。例：`binds(0)` → 槽 0 的两个 bind group。
    pub fn binds(&self, slot: usize) -> (wgpu::BindGroup, wgpu::BindGroup) {
        let views = self.lock();
        let v = &views[slot.min(views.len() - 1)];
        (v.bind.clone(), v.overlay_bind.clone())
    }

    /// 槽数。例：同一场景一帧画两处之后 → `2`。
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// 总有至少一个槽。例：任何时候 → `false`。
    pub fn is_empty(&self) -> bool {
        false
    }

    /// 为 `frame` 帧里的一个回调认领槽并写入视图（`prepare` 里调用）：同一帧里视图相同的共用，不同的各用一个，
    /// 别的帧认领过的可复用；不够时新分配，到 [`MAX_VIEW_SLOTS`] 为止。返回槽号。
    ///
    /// 例：同一帧两个视图 A、B → `claim(.., A, ..) == 0`、`claim(.., B, ..) == 1`；再来一个 A → `0`。
    pub fn claim(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: u64,
        view: ViewUniform,
        overlay: bool,
    ) -> usize {
        let mut views = self.lock();
        let found = views
            .iter()
            .position(|v| v.frame == frame && v.last == Some(view))
            .or_else(|| views.iter().position(|v| v.frame != frame));
        let i = match found {
            Some(i) => i,
            None if views.len() < MAX_VIEW_SLOTS => {
                views.push(ViewSlot::new(device, &self.layout));
                views.len() - 1
            }
            None => views.len() - 1,
        };
        let v = &mut views[i];
        v.frame = frame;
        v.write(queue, view);
        if overlay {
            v.write_overlay(queue, view);
        }
        i
    }
}
