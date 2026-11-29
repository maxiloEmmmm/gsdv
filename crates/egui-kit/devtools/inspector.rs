//! Resolves controls from the current semantic tree and injects regular egui input.
use super::{
    Command,
    transport::{Job, Payload},
};
use egui::{
    Context, Event, FullOutput, Id, Key, Modifiers, PointerButton, Pos2, RawInput, Rect,
    ViewportId, accesskit::TreeUpdate, plugin::Plugin,
};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::mpsc::Receiver;

/// The few passes needed by one command. Example: locate, press, release, then report the hit.
enum Stage {
    /// Inspect after the host has drawn the current UI.
    Inspect,
    /// Send a primary press on the next input pass.
    Press(Id, Pos2),
    /// Deliver the release on a later pass.
    Release(Id, Pos2),
    /// Return the widget egui actually clicked after the release.
    Verify(Id),
}

/// Inspector attached to one root viewport. Commands are serialized across all clients.
pub(super) struct Inspector {
    /// Requests submitted by the loopback listener.
    queue: Receiver<Job>,
    /// Command currently in flight, including its return address.
    active: Option<Job>,
    /// Viewport being processed, since egui has popped it before the output callback.
    root_pass: bool,
    /// Input and output callbacks share the current operation stage.
    stage: Stage,
}

/// Accessible widget geometry expressed in global logical points.
#[derive(Serialize)]
struct Node {
    /// Egui's persistent widget identifier encoded without loss.
    id: String,
    /// Accessible name supplied by the host.
    label: String,
    /// AccessKit role.
    role: String,
    /// Visual rectangle in the root viewport.
    rect: [f32; 4],
    /// Hit rectangle after clipping.
    hit_rect: [f32; 4],
    /// Stacking order and owner of the widget's layer.
    layer: String,
    /// Accepts interaction and belongs to an unblocked layer.
    enabled: bool,
    /// Has keyboard focus.
    focused: bool,
}

/// Format a lossless selector. Example: a node ID can be reused with click.
fn selector(id: Id) -> String {
    format!("#{:016x}", id.value())
}

/// Serialize the four edges in logical points. Example: left, top, right, bottom.
fn edges(rect: Rect) -> [f32; 4] {
    [rect.left(), rect.top(), rect.right(), rect.bottom()]
}

/// Read the text AccessKit uses for naming a control. A label's displayed text is its value.
fn name(node: &egui::accesskit::Node) -> Option<&str> {
    node.label().or_else(|| match node.role() {
        egui::Role::Label => node.value(),
        _ => None,
    })
}

/// Collect visible semantic nodes with a corresponding widget response. Example: a clipped-out item is omitted.
fn nodes(ctx: &Context, tree: &TreeUpdate) -> Vec<(Id, Node)> {
    // egui already flattens chained labelled_by relationships in the completed tree.
    let names: std::collections::HashMap<_, _> = tree
        .nodes
        .iter()
        .filter_map(|(id, node)| name(node).map(|label| (*id, label)))
        .collect();
    let mut result = Vec::new();
    for (raw, node) in &tree.nodes {
        // egui builds these nonzero, hashed identifiers with Id::accesskit_id in end_pass.
        let id = unsafe { Id::from_high_entropy_bits(raw.0) };
        let Some(response) = ctx.read_response(id) else {
            continue;
        };
        if !response.visible() || !response.interact_rect.is_positive() {
            continue;
        }
        let transform = ctx
            .layer_transform_to_global(response.layer_id)
            .unwrap_or_default();
        let rect = transform * response.rect;
        let hit = (transform * response.interact_rect).intersect(ctx.content_rect());
        if !hit.is_positive() || !hit.is_finite() {
            continue;
        }
        result.push((
            id,
            Node {
                id: selector(id),
                label: name(node).map(str::to_owned).unwrap_or_else(|| {
                    node.labelled_by()
                        .iter()
                        .filter_map(|id| names.get(id).copied())
                        .collect::<Vec<_>>()
                        .join(" ")
                }),
                role: format!("{:?}", node.role()),
                rect: edges(rect),
                hit_rect: edges(hit),
                layer: format!(
                    "{:?}/{}",
                    response.layer_id.order,
                    selector(response.layer_id.id)
                ),
                enabled: response.enabled()
                    && ctx.memory(|m| m.allows_interaction(response.layer_id)),
                focused: raw == &tree.focus,
            },
        ));
    }
    result.sort_unstable_by_key(|(id, _)| id.value());
    result
}

/// Build a primary pointer transition. Example: pressed=false releases the button at the same position.
fn pointer(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

impl Inspector {
    /// Receive remote requests at frame boundaries. Example: a pending Find wakes an idle host.
    pub(super) fn new(queue: Receiver<Job>) -> Self {
        Self {
            queue,
            active: None,
            root_pass: false,
            stage: Stage::Inspect,
        }
    }

    /// Resolve a query or schedule a click against this completed pass.
    fn inspect(
        &mut self,
        ctx: &Context,
        tree: &TreeUpdate,
        cmd: &Command,
    ) -> Result<Option<Value>, String> {
        match cmd {
            Command::Key { .. } | Command::Text { .. } => Ok(Some(json!({"applied":true}))),
            Command::Hit { .. } => Ok(Some(ctx.interaction_snapshot(|s| {
                let mut hovered: Vec<_> = s.hovered.iter().copied().map(selector).collect();
                let mut contains: Vec<_> =
                    s.contains_pointer.iter().copied().map(selector).collect();
                hovered.sort();
                contains.sort();
                json!({"hovered":hovered,"contains":contains})
            }))),
            _ => {
                let mut all = nodes(ctx, tree);
                match cmd {
                    Command::List => Ok(Some(json!(
                        all.into_iter()
                            .map(|(_, n)| n)
                            .filter(|n| !n.label.is_empty())
                            .collect::<Vec<_>>()
                    ))),
                    Command::Focus => Ok(Some(json!(
                        all.into_iter().map(|(_, n)| n).find(|n| n.focused)
                    ))),
                    Command::Find { target } | Command::Click { target } => {
                        all.retain(|(_, n)| n.id == *target || n.label == *target);
                        if matches!(cmd, Command::Find { .. }) {
                            return Ok(Some(json!(
                                all.into_iter().map(|(_, n)| n).collect::<Vec<_>>()
                            )));
                        }
                        let [(id, item)] = all.as_slice() else {
                            return Err(format!(
                                "expected one target {target:?}, found {}",
                                all.len()
                            ));
                        };
                        if !item.enabled {
                            return Err(format!(
                                "target {target:?} is disabled or blocked by a modal"
                            ));
                        }
                        let [x0, y0, x1, y1] = item.hit_rect;
                        self.stage =
                            Stage::Press(*id, egui::pos2((x0 + x1) * 0.5, (y0 + y1) * 0.5));
                        ctx.request_repaint();
                        Ok(None)
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}

impl Plugin for Inspector {
    /// Name this plugin in egui's profiler. Example: frame capture -> egui-kit inspector.
    fn debug_name(&self) -> &'static str {
        "egui-kit inspector"
    }

    /// Inject one command into native input before egui resolves widget hits.
    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        self.root_pass = input.viewport_id == ViewportId::ROOT;
        if !self.root_pass {
            return;
        }
        if self.active.is_none() {
            let Ok(job) = self.queue.try_recv() else {
                return;
            };
            self.stage = Stage::Inspect;
            self.active = Some(job);
        }
        let job = self.active.as_ref().unwrap();
        // Only cancel before press. An injected press must always receive its matching release.
        if job.reply.is_closed() && matches!(self.stage, Stage::Inspect | Stage::Press(..)) {
            self.active = None;
            ctx.request_repaint();
            return;
        }
        ctx.enable_accesskit();
        match self.stage {
            Stage::Press(id, pos) => {
                input.events.push(Event::PointerMoved(pos));
                input.events.push(pointer(pos, true));
                self.stage = Stage::Release(id, pos);
                ctx.request_repaint();
            }
            Stage::Release(id, pos) => {
                input.events.push(pointer(pos, false));
                self.stage = Stage::Verify(id);
            }
            Stage::Inspect => match &job.command {
                Command::Hit { x, y } => input.events.push(Event::PointerMoved(egui::pos2(*x, *y))),
                Command::Text { text } => input.events.push(Event::Text(text.clone())),
                Command::Key { key } => {
                    if let Some(key) = Key::from_name(key) {
                        for pressed in [true, false] {
                            input.events.push(Event::Key {
                                key,
                                physical_key: Some(key),
                                pressed,
                                repeat: false,
                                modifiers: Modifiers::NONE,
                            });
                        }
                    } else {
                        let job = self.active.take().unwrap();
                        let _ = job.reply.send(Err("unknown egui key".into()));
                        ctx.request_repaint();
                    }
                }
                _ => {}
            },
            Stage::Verify(_) => {}
        }
    }

    /// Reply from the completed viewport. Screenshots use the renderer's asynchronous readback.
    fn output_hook(&mut self, ctx: &Context, out: &mut FullOutput) {
        if !self.root_pass {
            return;
        }
        let Some(job) = self.active.take() else {
            return;
        };
        let result = match self.stage {
            Stage::Release(..) | Stage::Press(..) => {
                self.active = Some(job);
                return;
            }
            Stage::Verify(id) => {
                let actual = ctx.interaction_snapshot(|s| s.clicked);
                if actual == Some(id) {
                    Ok(Some(json!({"clicked":selector(id)})))
                } else {
                    Err(format!(
                        "expected hit {}, actual {:?}",
                        selector(id),
                        actual.map(selector)
                    ))
                }
            }
            Stage::Inspect => {
                if matches!(job.command, Command::Screenshot) {
                    // Output hooks run after egui takes its viewport commands. Append to the
                    // output eframe is about to submit so this callback captures that frame.
                    let Some(viewport) = out.viewport_output.get_mut(&ViewportId::ROOT) else {
                        let _ = job.reply.send(Err("missing root viewport output".into()));
                        return;
                    };
                    viewport.commands.push(egui::ViewportCommand::Screenshot(
                        egui::ScreenshotCallback::new(move |img| {
                            let _ = job.reply.send(Ok(Payload::Image(img)));
                        }),
                    ));
                    ctx.request_repaint();
                    return;
                }
                match &out.platform_output.accesskit_update {
                    Some(tree) => self.inspect(ctx, tree, &job.command),
                    None => Err("host did not produce an accessibility tree".into()),
                }
            }
        };
        match result {
            Ok(None) => {
                self.active = Some(job);
                return;
            }
            Ok(Some(json)) => {
                let _ = job.reply.send(Ok(Payload::Json(json)));
            }
            Err(error) => {
                let _ = job.reply.send(Err(error));
            }
        }
        if !self.queue.is_empty() {
            ctx.request_repaint();
        }
    }
}
