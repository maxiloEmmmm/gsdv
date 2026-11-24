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
- `set` / `append` / `status` / `close` to a panel id that is not open fail (exit 1) instead of
  opening an empty panel; create the panel first with `open` (or a `layout` event).
- The user may have hidden the panel (F3) or moved it; layout and size chosen by the user win over
  later `layout` events.

## `panel send` exits 2 about stdin

`send` without a JSON argument (or with `-`) reads stdin. It refuses a terminal on stdin (nobody
would type the JSON, so it would wait forever) and gives up after 10 s without new data and no end
of input. Pass the JSON as an argument, or pipe it: `… panel send --id ID - <<'JSON'` … `JSON`, or
`< events.json`.

## Invalid events and exit codes

`gsdv panel` waits for gsdv to apply its events and reports each rejected one on stderr:

```text
$ gsdv panel set --id plna --block md --md "…"
gsdv panel: error: set: unknown panel id `plna`
  hint: did you mean `plan`? open panels: `plan`; use `gsdv panel open --id plna` (or a `layout` event) to create it
$ echo $?
1
```

- exit 0: applied (or outside gsdv / gsdv unreachable / an older gsdv that does not acknowledge).
- exit 1: gsdv rejected at least one event: unknown panel id (`set`, `append`, `status`, `close`
  never create panels; `open` / `layout` do), unknown block id (the hint lists the panel's blocks or
  the closest match), wrong field types (`set` a progress block with a `type` change, `append` rows
  to a progress block, …). Several events in one `send` are reported as `event N (op): …`;
  accepted events in the same command are still applied.
- exit 2: usage errors and events that fail local validation (unknown op, malformed JSON, bad
  enum values); nothing is sent.
- If gsdv is busy and does not answer within ~2 s, the command exits 0 with
  `gsdv panel: no acknowledgement from gsdv …` on stderr; the update was sent but not confirmed.

Rejected events are also counted in the panel header ("N invalid updates" with the last error).
`gsdv watch` does not wait for acknowledgements (no latency on the hot path): unknown block ids are
only counted in the header, and an unknown panel id opens a new panel. `gsdv watch` passes lines
that start with `::gsdv ` but are not valid JSON through unchanged, and when the command ends
(inside gsdv) prints one stderr summary of invalid event lines with the first error. Numbers must be JSON numbers: `0.5`, not `.5` (what `bc` prints) or `"50%"`; for
progress prefer `"value": i, "max": n` over float maths in shell.

## Too large

Frames are limited to 64 KB; put large content in files (`md.file`, `image.path`; `md.file` is read
up to 512 KB) and stream chart rows with `append` instead of resending the layout.
