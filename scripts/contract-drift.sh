#!/usr/bin/env bash
set -euo pipefail
rg -q '48465cc6e5c244f885ea652a89c138d5e58abd3e' Cargo.toml
rg -q '1e10f44def930d797352a3ccc504438d33e0b618' vendor/ruv-drone-rrt-apf/UPSTREAM.md
rg -q '"maplibre-gl": "6.21.0"' package.json
rg -q '"@deck.gl/core": "9.4.2"' package.json
rg -q '"apache-arrow": "21.2.0"' package.json
rg -q '"h3-js": "4.5.0"' package.json
rg -q 'pub fn analyze' src/lib.rs
cmp src/integrations/ruv_drone_apf.rs vendor/ruv-drone-rrt-apf/src/lib.rs
for field in route_id point_index x_m y_m is_baseline; do rg -q "$field" contracts/route-arrow-ipc.md; done
test -s web/generated/shadebound_bg.wasm
