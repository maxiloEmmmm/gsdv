#!/usr/bin/env bash
# Live Panel demo: one-shot result report in a modal (Esc hides it, `x` closes it).
# Run inside gsdv:  bash examples/panel/report.sh
set -euo pipefail
gsdv panel send --id report '{"op":"layout","title":"Results","layout":"modal","blocks":[
  {"type":"row","children":[
    {"id":"before","type":"stat","label":"before","value":"812 ms"},
    {"id":"after","type":"stat","label":"after","value":"148 ms","delta":"-82%","tone":"good"}]},
  {"id":"table","type":"table","columns":["route","before","after"],
   "rows":[["/search","812 ms","148 ms"],["/login","95 ms","90 ms"]]},
  {"id":"notes","type":"md","text":"Cache hit rate went from **12%** to **91%**."}]}'
gsdv panel status --id report --state ok --text "report ready"
