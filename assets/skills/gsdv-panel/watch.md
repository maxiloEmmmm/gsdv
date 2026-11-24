# Progress of long-running commands: `gsdv watch`

## Usage: `"${GSDV_BIN:-gsdv}" watch [options] -- cmd args…`

Runs `cmd` transparently: stdin is inherited, stdout/stderr are passed through byte-for-byte, the
exit code is the command's (signals → 128+N). Only lines that are panel events are removed.

Events can come from:

- **marker lines** on stdout or stderr: a whole line `::gsdv {json}` (or `::gsdv [json, …]`).
  Invalid JSON is passed through unchanged, so mistakes stay visible.
- **side channel**: write one JSON event per line to fd `$GSDV_PANEL_FD` (3) or the path
  `$GSDV_PANEL_PIPE` — stdout stays untouched.

By default no panel opens; the first event opens it.

| Option | Effect |
|---|---|
| `--id ID` | panel id (default `watch-<pid>`); reuse it to update the same panel across runs |
| `--title T` | panel title (default: the command line) |
| `--layout right\|bottom\|modal\|auto` | where the panel goes (default auto: right when wide, bottom when narrow) |
| `--panel` | open a **default panel** right away: title, elapsed time, last output lines (`_log`), final status (`_status`) |
| `--delay MS` | with `--panel`: only open the default panel if the command is still running after MS; quicker commands open nothing |
| `--lines N` | lines kept in the default `_log` block (default 200, max 2000) |

When the command ends, watch reports `ok` / `failed` with the exit code; the panel stays until the
user closes it. If your script sends its own `layout`, it replaces the default one; include blocks
with ids `_log` / `_status` to keep the automatic log tail / exit status.

## Templates

Bash — progress + streaming chart + log via marker lines:

```bash
#!/usr/bin/env bash
emit() { printf '::gsdv %s\n' "$(printf '%s' "$1" | tr -d '\n')"; }  # one event per line
emit '{"op":"layout","title":"Benchmark","layout":"right","blocks":[
  {"id":"p","type":"progress","value":0,"label":"0 / 20"},
  {"id":"lat","type":"chart","window":200,"spec":{"type":"line","encode":{"x":"i","y":"ms"}}},
  {"id":"log","type":"log","lines":50}]}'
for i in $(seq 1 20); do
  ms=$((RANDOM % 50 + 10))
  emit "{\"op\":\"append\",\"id\":\"lat\",\"rows\":[{\"i\":$i,\"ms\":$ms}]}"
  emit "{\"op\":\"set\",\"id\":\"p\",\"value\":$i,\"max\":20,\"label\":\"$i / 20\"}"
  echo "case $i: ${ms}ms"            # normal output: still printed
  emit "{\"op\":\"append\",\"id\":\"log\",\"lines\":[\"case $i: ${ms}ms\"]}"
  sleep 0.2
done
```

Run it with `"${GSDV_BIN:-gsdv}" watch -- ./bench.sh`.

Python — side channel, stdout untouched:

```python
import json, os, time
fd = int(os.environ.get("GSDV_PANEL_FD", "-1"))
out = os.fdopen(fd, "w", buffering=1) if fd >= 0 else None
def emit(event):
    if out:
        out.write(json.dumps(event) + "\n")

emit({"op": "layout", "title": "Migration", "blocks": [
    {"id": "steps", "type": "steps", "items": [{"text": t} for t in ["dump", "transform", "load"]]},
    {"id": "rows", "type": "stat", "label": "rows", "value": 0}]})
for i, step in enumerate(["dump", "transform", "load"]):
    emit({"op": "set", "id": "steps", "patch": {str(i): {"state": "doing"}}})
    time.sleep(1)
    emit({"op": "set", "id": "rows", "value": (i + 1) * 1000, "tone": "good"})
    emit({"op": "set", "id": "steps", "patch": {str(i): {"state": "done"}}})
print("migration finished")
```

Run it with `"${GSDV_BIN:-gsdv}" watch -- python3 migrate.py`.

Default panel for an ordinary command (only if it runs longer than 1 s):

```sh
"${GSDV_BIN:-gsdv}" watch --panel --delay 1000 -- cargo test
```
