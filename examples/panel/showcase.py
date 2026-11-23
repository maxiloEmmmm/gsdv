#!/usr/bin/env python3
"""Live Panel showcase: one rich, continuously updating panel (a simulated load test).

Shows every block type working together — Markdown text (incl. an embedded ```chart),
stat cards, progress, a streaming multi-series line chart, a live-ranked bar chart, a donut,
a steps checklist, an appended table and a log tail — all updated twice a second.

Run inside gsdv:   gsdv watch --id showcase -- python3 examples/panel/showcase.py [seconds]
Outside gsdv it just prints its normal progress lines (watch strips the `::gsdv ` lines).
"""

import json
import math
import random
import sys
import time

DURATION = float(sys.argv[1]) if len(sys.argv) > 1 else 90.0
TICK = 0.5
random.seed(7)


def emit(event):
    print("::gsdv " + json.dumps(event, ensure_ascii=False), flush=True)


def say(line):
    print(line, flush=True)


ENDPOINTS = ["/api/search", "/api/orders", "/api/users", "/api/cart", "/api/pay", "/api/feed"]
PHASES = ["warm up", "ramp to 2k rps", "steady 2k rps", "spike 5k rps", "cool down"]

INTRO = """**Load test · checkout service** — staging, 6 endpoints, 3 regions.

Watching latency, throughput and errors while traffic ramps through five phases.
The panel is driven by this script's `::gsdv` lines; its normal stdout still goes to the terminal.

```chart
{"type": "area", "height": 96,
 "data": [{"h": 0, "rps": 120}, {"h": 3, "rps": 80}, {"h": 6, "rps": 340}, {"h": 9, "rps": 1450},
          {"h": 12, "rps": 1980}, {"h": 15, "rps": 1760}, {"h": 18, "rps": 2210}, {"h": 21, "rps": 900}],
 "encode": {"x": "h", "y": "rps"}, "axis": {"x": {"title": "yesterday (hour)"}, "y": {"title": false}},
 "style": {"fillOpacity": 0.4}}
```"""

emit({
    "op": "layout",
    "title": "Load test · checkout",
    "layout": "right",
    "blocks": [
        {"id": "intro", "type": "md", "text": INTRO},
        {"type": "row", "children": [
            {"id": "rps", "type": "stat", "label": "throughput", "value": "0 rps"},
            {"id": "p99", "type": "stat", "label": "p99 latency", "value": "—"},
            {"id": "err", "type": "stat", "label": "error rate", "value": "0.00%"},
            {"id": "cpu", "type": "stat", "label": "CPU", "value": "0%"},
        ]},
        {"id": "progress", "type": "progress", "value": 0, "label": "starting"},
        {"type": "row", "weights": [3, 2], "children": [
            {"id": "latency", "type": "chart", "height": 200, "window": 240, "spec": {
                "type": "line",
                "encode": {"x": "t", "y": "ms", "color": "series"},
                "axis": {"x": {"title": "seconds"}, "y": {"title": "latency ms"}},
                "scale": {"color": {"domain": ["p50", "p95", "p99"]}}}},
            {"id": "endpoints", "type": "chart", "height": 200, "spec": {
                "type": "interval",
                "encode": {"x": "endpoint", "y": "rps", "color": "endpoint"},
                "transform": [{"type": "sortX", "by": "y", "reverse": True}],
                "coordinate": {"transform": [{"type": "transpose"}]},
                "labels": [{"text": "rps", "transform": [{"type": "overflowHide"}]}],
                "axis": {"x": {"title": False}, "y": False}, "legend": False,
                "animate": {"update": {"duration": 400}}}},
        ]},
        {"type": "row", "weights": [2, 3], "children": [
            {"id": "codes", "type": "chart", "height": 160, "spec": {
                "type": "interval",
                "encode": {"y": "n", "color": "code"},
                "transform": [{"type": "stackY"}],
                "coordinate": {"type": "theta", "innerRadius": 0.55},
                "legend": {"color": {"position": "right"}},
                "scale": {"color": {"domain": ["2xx", "3xx", "4xx", "5xx"],
                                    "range": ["#22c55e", "#3b82f6", "#f59e0b", "#ef4444"]}}}},
            {"id": "phases", "type": "steps",
             "items": [{"id": f"p{i}", "text": p, "state": "todo"} for i, p in enumerate(PHASES)]},
        ]},
        {"id": "incidents", "type": "table", "columns": ["time", "endpoint", "event"], "max_rows": 6},
        {"id": "log", "type": "log", "lines": 6},
    ],
})

start = time.time()
tick = 0
codes = {"2xx": 0, "3xx": 0, "4xx": 0, "5xx": 0}
phase_index = -1
say(f"load test started, {DURATION:.0f}s")

while True:
    elapsed = time.time() - start
    if elapsed >= DURATION:
        break
    frac = elapsed / DURATION
    phase = min(int(frac * len(PHASES)), len(PHASES) - 1)
    if phase != phase_index:
        if phase_index >= 0:
            emit({"op": "set", "id": "phases", "patch": {str(phase_index): {"state": "done"}}})
        emit({"op": "set", "id": "phases", "patch": {str(phase): {"state": "doing"}}})
        emit({"op": "append", "id": "log", "lines": [f"\x1b[36mphase\x1b[0m {PHASES[phase]}"]})
        say(f"[{elapsed:5.1f}s] phase: {PHASES[phase]}")
        phase_index = phase

    # 流量曲线：随阶段上升，尖峰阶段加大波动。
    target = [300, 1200, 2000, 5000, 600][phase]
    rps = target * (0.9 + 0.2 * random.random()) + 120 * math.sin(tick / 3)
    spike = phase == 3
    p50 = 18 + rps / 400 + random.random() * 3
    p95 = p50 * (1.8 + (0.8 if spike else 0.2) * random.random())
    p99 = p95 * (1.3 + (1.2 if spike else 0.3) * random.random())
    err = (0.002 + (0.03 if spike else 0.0) * random.random()) * 100
    cpu = min(97, 15 + rps / 60 + random.random() * 6)

    t = round(elapsed, 1)
    emit({"op": "append", "id": "latency", "rows": [
        {"t": t, "series": "p50", "ms": round(p50, 1)},
        {"t": t, "series": "p95", "ms": round(p95, 1)},
        {"t": t, "series": "p99", "ms": round(p99, 1)},
    ]})
    emit({"op": "set", "id": "rps", "value": f"{rps:,.0f} rps",
          "delta": f"{(rps - target) / target * 100:+.0f}%", "tone": "neutral"})
    emit({"op": "set", "id": "p99", "value": f"{p99:.0f} ms",
          "tone": "bad" if p99 > 120 else "good"})
    emit({"op": "set", "id": "err", "value": f"{err:.2f}%",
          "tone": "bad" if err > 1 else "good"})
    emit({"op": "set", "id": "cpu", "value": f"{cpu:.0f}%",
          "tone": "bad" if cpu > 85 else "neutral"})
    emit({"op": "set", "id": "progress", "value": round(frac, 3),
          "label": f"{PHASES[phase]} · {elapsed:.0f}s / {DURATION:.0f}s"})

    # 各接口的吞吐：每秒重新排名，条形图用 update 动画滑到新位置。
    if tick % 2 == 0:
        weights = [3.2, 2.4, 1.6, 1.3, 0.8, 0.6]
        rows = []
        for name, w in zip(ENDPOINTS, weights):
            jitter = 0.6 + 0.8 * random.random()
            rows.append({"endpoint": name, "rps": round(rps * w / sum(weights) * jitter)})
        emit({"op": "set", "id": "endpoints", "data": rows})

    # 状态码占比。
    codes["2xx"] += int(rps * 0.9)
    codes["3xx"] += int(rps * 0.06)
    codes["4xx"] += int(rps * 0.035)
    codes["5xx"] += int(rps * err / 100)
    if tick % 2 == 0:
        emit({"op": "set", "id": "codes",
              "data": [{"code": c, "n": n} for c, n in codes.items()]})

    # 偶发事件：进表格和日志。
    if p99 > 150 or err > 2:
        endpoint = random.choice(ENDPOINTS)
        event = f"p99 {p99:.0f}ms" if p99 > 150 else f"errors {err:.1f}%"
        emit({"op": "append", "id": "incidents",
              "rows": [[time.strftime("%H:%M:%S"), endpoint, event]]})
        emit({"op": "append", "id": "log",
              "lines": [f"\x1b[31mwarn\x1b[0m {endpoint}: {event}"]})
        say(f"[{elapsed:5.1f}s] warn {endpoint}: {event}")
    elif tick % 6 == 0:
        emit({"op": "append", "id": "log",
              "lines": [f"\x1b[32mok\x1b[0m {rps:,.0f} rps, p99 {p99:.0f}ms"]})

    tick += 1
    time.sleep(TICK)

emit({"op": "set", "id": "phases", "patch": {str(phase_index): {"state": "done"}}})
emit({"op": "set", "id": "progress", "value": 1, "label": "finished"})
emit({"op": "append", "id": "log", "lines": ["\x1b[32mdone\x1b[0m load test finished"]})
emit({"op": "status", "state": "ok", "text": "load test finished"})
say("load test finished")
