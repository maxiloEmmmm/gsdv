#!/usr/bin/env python3
"""Live Panel demo: a steps panel driven through the side channel (stdout stays untouched).

Run inside gsdv:  gsdv watch -- python3 examples/panel/migrate.py
"""
import json
import os
import sys
import time

fd = int(os.environ.get("GSDV_PANEL_FD", "-1"))
side = os.fdopen(fd, "w", buffering=1) if fd >= 0 else None


def emit(event):
    if side:
        side.write(json.dumps(event) + "\n")


steps = ["dump tables", "transform rows", "load into new schema", "verify counts"]
pause = float(sys.argv[1]) if len(sys.argv) > 1 else 0.6
emit({"op": "layout", "title": "Migration demo", "layout": "bottom", "blocks": [
    {"id": "steps", "type": "steps", "items": [{"text": text} for text in steps]},
    {"id": "rows", "type": "stat", "label": "rows migrated", "value": 0},
]})
for index, text in enumerate(steps):
    emit({"op": "set", "id": "steps", "patch": {str(index): {"state": "doing"}}})
    time.sleep(pause)
    emit({"op": "set", "id": "rows", "value": (index + 1) * 2500, "tone": "good"})
    emit({"op": "set", "id": "steps", "patch": {str(index): {"state": "done"}}})
    print(f"{text}: done", flush=True)
print("migration finished")
