## 在业务浮层栈上绘制 Drawer 和 Modal

这个页面有一个用户抽屉和一个确认框。业务用 `OverlayId` 标识每次打开的实例，按钮投递事件，drain 更新栈。组件用各自的 `egui::Id` 跟踪焦点和动效。每帧都调用这两个组件，业务层关闭后继续传入 `open = false`，组件便能画完退场动画。

```rust
use egui::{Id, Ui};
use egui_antd::{Button, DialogAction, DialogFooter, DialogOptions, DrawerPlacement,
                DrawerPresentation, TextKind, drawer_with, modal_with, typography};
use uiloop::{OverlayId, OverlayStack};

/// 业务上可打开的浮层，例如编辑用户 42，再确认是否保存。
#[derive(Clone, Copy, PartialEq)]
enum Layer { EditUser(u64), ConfirmSave(u64) }

/// 页面按钮与浮层共用事件队列。例如过期的 Close(id) 只会尝试关闭原实例。
enum Event { Open(Layer), Close(OverlayId), Save(OverlayId) }

#[derive(Default)]
struct Users {
    /// 当前业务浮层，例如抽屉以及叠在上面的确认框。
    overlays: OverlayStack<Layer>,
    /// 等待下一次 drain 的用户意图。
    events: Vec<Event>,
    /// 最近确认保存的用户。
    saved: Option<u64>,
}

impl Users {
    /// 帧开始时消费事件。例如 Save(id) 只提交仍存在的确认框。
    fn drain(&mut self) {
        for event in self.events.drain(..) {
            match event {
                Event::Open(layer) => { self.overlays.push(layer); }
                Event::Close(id) => { self.overlays.remove(id); }
                Event::Save(id) => {
                    if let Some(Layer::ConfirmSave(user)) = self.overlays.remove(id) {
                        self.saved = Some(user);
                    }
                }
            }
        }
    }

    /// 将两个业务浮层投影成组件参数。例如关闭确认框时，编辑抽屉继续显示。
    fn view(&mut self, ui: &mut Ui) {
        if ui.add(Button::new("Edit user 42")).clicked() {
            self.events.push(Event::Open(Layer::EditUser(42)));
        }
        let drawer = self.overlays.top_matching(|l| matches!(l, Layer::EditUser(_)));
        let confirm = self.overlays.top_matching(|l| matches!(l, Layer::ConfirmSave(_)));
        let mut drawer_open = drawer.is_some();
        let mut modal_open = confirm.is_some();
        let ctx = ui.ctx();
        let result = drawer_with(ctx, Id::unique("users/editor"), &mut drawer_open,
            "Edit user", DrawerPlacement::Right,
            DialogOptions { keyboard: !modal_open, ..Default::default() },
            DrawerPresentation::default(),
            |ui| ui.add(Button::primary("Save edits")).clicked());
        if let (Some((id, &Layer::EditUser(user))), Some(result)) = (drawer, result) {
            if result.action.is_some() {
                self.events.push(Event::Close(id));
            } else if result.inner {
                self.events.push(Event::Open(Layer::ConfirmSave(user)));
            }
        }
        let result = modal_with(ctx, Id::unique("users/confirm-save"), &mut modal_open,
            "Save edits?", DialogOptions { footer: Some(DialogFooter::default()),
                                          ..Default::default() },
            |ui| { typography(ui, TextKind::Body, "Save changes to this user?"); }, None);
        if let (Some((id, _)), Some(action)) = (confirm, result.and_then(|r| r.action)) {
            self.events.push(match action {
                DialogAction::Confirm => Event::Save(id),
                DialogAction::Cancel | DialogAction::Dismiss => Event::Close(id),
            });
        }
        if !self.events.is_empty() {
            ctx.request_repaint();
        }
    }
}
# use egui_kittest::{Harness, kittest::Queryable};
# let mut h = Harness::builder().with_size([900.0, 650.0]).build_ui_state(
#     |ui, app: &mut Users| { app.drain(); app.view(ui); }, Users::default());
# h.get_by_label("Edit user 42").click();
# h.run_steps(24);
# h.get_by_label("Save edits").click();
# h.run_steps(24);
# assert_eq!(h.state().overlays.iter().len(), 2);
# h.key_press(egui::Key::Escape);
# h.run_steps(24);
# assert_eq!(h.state().overlays.iter().len(), 1);
# assert_eq!(h.state().saved, None);
# h.get_by_label("Save edits").click();
# h.run_steps(24);
# h.get_by_label("OK").click();
# h.run_steps(24);
# assert_eq!(h.state().saved, Some(42));
```
