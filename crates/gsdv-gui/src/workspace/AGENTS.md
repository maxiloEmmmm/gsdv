# GUI Instructions

The event loop itself (uiloop, `AppEvent`, deadlines, terminal drain) is described in
`docs/gui-event-architecture.md`. This file lists the rules GUI code must keep.

## No Native egui Look

Everything visible comes from `egui-antd` or is painted by gsdv itself: no `ui.button`, `small_button`,
`checkbox`, `separator`, `ComboBox`, plain `ScrollArea` bars, `on_hover_text` and the like. Plain
`ui.label` may set text, and egui's layout, input, focus and text editing stay in use. The full rule is in
`crates/egui-antd/AGENTS.md`. A component that is missing there is added there.

## Logic And Render Model

eframe 0.38 calls `App::logic` and then `App::ui` for every pass (`app.rs`):

1. `logic` -> `process_logic_events`: drains already queued `AppEvent`s through
   `uiloop::egui::EguiFrames::logic` without waiting. When the window is hidden, eframe
   calls only this.
2. `ui` -> `process_update_events` (`EguiFrames::begin_ui`: waits for the frame slot while
   still draining events), then paint, then `finish_update_frame` (`EguiFrames::end_ui`
   schedules the next wake-up). Later multipass passes neither wait nor drain.

There is exactly one UI-state queue: the uiloop `Runtime<AppEvent>`. `app_event_tx` is its
`Sender`. The drain respects the event budget; leftover events stay queued in order.

Heavy work is forbidden in event handlers and in every render/layout path. This includes
Markdown parsing, filesystem reads or writes, outline rebuilds, status file parsing,
script directory scanning, git work, process spawning, and similar slow operations.
When an event would trigger heavy work, dispatch it to the background runtime and
return immediately.

Background tasks must not mutate render-owned app state directly. They may only
produce immutable result events and send them on `app_event_tx`. The next drain merges
them on the main thread with only the small state change rendering needs.

`Sender::send` already wakes egui through the shared `RepaintGate`. Do not call
`request_repaint` after sending, and do not request another render for the same logical
change: the frame that drains the event paints it.

The render phase must be dumb: read already-prepared state, run egui layout, and
paint. Layout calculation is allowed. Parsing, IO, event handling, diffing,
persistence, process work, and heavy CPU or clone-heavy data preparation are not
allowed in render paths.

Derived rendering is allowed in render paths when its inputs were already prepared
off the render path, its cost is bounded, and its result is cached by its inputs
(for example rasterizing a chart whose spec was parsed and prepared in the
background: layout + rasterize, reused while size and interaction state are
unchanged). If such work can become unbounded (huge data), move it to the
background instead of to another main-thread phase. In egui, remember that one
frame may run `ui` more than once: derived results must be cached, never rebuilt
per pass.

## Keyboard Event Routing

Keyboard handling is route-first, not a global shortcut blob. It runs in the input
runtime (`app_input.rs`), off the drain:

- Each first pass, `send_input_runtime_request` snapshots the egui input plus a read-only
  `InputRuntimeRequest` of the routing state (top input layer, center mode, focus flags)
  and sends it to the input runtime.
- `process_input_runtime_request` is the single keyboard entrypoint. It returns concrete
  `AppEvent`s (`InputUiCommand`, `InputTerminalBytes`, ...); it never touches app state.
- `input_runtime_keyboard_action` dispatches by the layer that was on top when the input
  was snapshotted: image gallery, dialogs (App / Quick), extra tools, notifications,
  Helix drawer, workspace terminal drawer, Live Panel. A layer that owns the keyboard
  consumes or suppresses the key; it does not fall through to the workspace route.
- In an NMK workspace only a short list of global commands is read; the NMK fields keep
  their native editing keys.
- With no owning layer, `read_base_route_command_for_input` handles global
  route-switching shortcuts (workspace terminal, notifications, agent/markdown toggle,
  Helix drawer, workspace switching). If it returns a command, that command wins.
- Otherwise `input_runtime_workspace_route_action` dispatches by center mode: Agent or
  Editor / Preview.
- Agent mode owns its embedded terminal: it decides whether a shortcut is consumed
  locally or passed to its terminal path.
- Hovering the outline tree means outline-local shortcuts may consume input instead of
  the Agent terminal.
- Do not create shadow route enums or context structs that duplicate app state; the
  request snapshot only copies what routing reads.
