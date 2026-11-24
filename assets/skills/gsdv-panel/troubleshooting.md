# Troubleshooting

## `gsdv` not found, or it starts the whole app / does not know `panel`

Terminals started by gsdv set `$GSDV_BIN` to the running gsdv and put a private shim directory first
on `PATH`. Command runners that start a login shell (Codex's `exec_command`, for example) rebuild
`PATH`, so the shim is lost and a bare `gsdv` may be missing or an old install from before `panel` /
`watch` existed (old builds ignore the subcommand and launch the app, which then hangs the tool
call). Environment variables survive the login shell, so call `"${GSDV_BIN:-gsdv}"`; outside gsdv,
`~/.gsdv/hooks/gsdv` is the installed shim. `"$GSDV_BIN" --version` shows which build answers.

## Nothing shows up

- Outside gsdv (no `GSDV_HOOK_ENDPOINT`) or when gsdv is unreachable, `gsdv panel` exits 0 and
  `gsdv watch` just runs the command: both are safe to call anywhere.
- Live panels need a unix socket: on Windows they are not supported yet (commands run, no panel).
- A new panel id opens a new (empty) panel, so reuse the exact `--id` for updates.
- The user may have hidden the panel (F3) or moved it; layout and size chosen by the user win over
  later `layout` events.

## `panel send` exits 2 about stdin

`send` without a JSON argument (or with `-`) reads stdin. It refuses a terminal on stdin (nobody
would type the JSON, so it would wait forever) and gives up after 10 s without new data and no end
of input. Pass the JSON as an argument, or pipe it: `… panel send --id ID - <<'JSON'` … `JSON`, or
`< events.json`.

## Invalid events

Unknown block ids are ignored and counted ("N invalid updates" in the panel header with the last
error); a new panel id opens a new (empty) panel, so reuse the exact `--id`. `gsdv panel` only
checks events locally (exit 2 on malformed ones); it does not hear back from the panel.
`gsdv watch` passes lines that start with `::gsdv ` but are not valid JSON through unchanged, and
when the command ends (inside gsdv) prints one stderr summary of invalid event lines with the
first error. Numbers must be JSON numbers: `0.5`, not `.5` (what `bc` prints) or `"50%"`; for
progress prefer `"value": i, "max": n` over float maths in shell.

## Too large

Frames are limited to 64 KB; put large content in files (`md.file`, `image.path`; `md.file` is read
up to 512 KB) and stream chart rows with `append` instead of resending the layout.
