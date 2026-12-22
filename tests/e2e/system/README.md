# System-bound GUI checks

Scripts here need a real desktop window and a real OS mechanism (system clipboard, input method,
display scale) that headless egui_kittest cannot stand in for. They are not part of the regular
runs; run one by hand when the mechanism it covers changes.

What the window draws and how it reacts to input is tested in `crates/gsdv-gui/tests/*_kittest.rs`.
Keep only the OS-dependent step here.

- `gui_remote_agent_image.sh`: `POST /api/agent/image` puts the picture on the macOS clipboard and
  sends the paste key to the Agent PTY.
- `gui_macos_quit.sh`: Cmd+Q / the menu's Quit (AppKit `terminate:`) with unsaved work reaches the
  app as a close request, so it can ask; without it the process ends.
