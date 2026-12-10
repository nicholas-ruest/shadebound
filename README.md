# ◒ Shadebound — gentler indoor routes

Shadebound helps a visitor rehearse a route through a library, museum, school,
or civic venue without averaging away a personal limit. Set separate ceilings
for noise, heat and crowding, require step-free access, and compare the shortest
line with a locally calculated supported route. It runs entirely in the browser:
no account, live location, camera, microphone, or uploaded plan.

![Shadebound desktop route rehearsal](docs/screenshots/desktop.png)

## Enterprise-company and foundation integrations

| Project | Maintainer / company | License | Pinned release and revision | Concrete role and execution location | Tested success / rejection | Capability lost if removed |
|---|---|---|---|---|---|---|
| [H3](https://github.com/uber/h3-js) | Uber | Apache-2.0 | h3-js 4.5.0, `0528be6ef20186f6c201bdb428652fc9de9bba6d` | Browser runtime converts accepted vertices into resolution-12 support cells in `web/src/main.ts` | Valid route produces cells; invalid coordinates/resolution throw in the presentation boundary | Spatial support-cell overlay disappears |
| [deck.gl](https://github.com/visgl/deck.gl) | vis.gl / OpenJS Foundation | MIT | 9.4.2, `db4bbe3232f4e513c647b572fb4c209e27b6624f` | `PathLayer`, `PolygonLayer`, and `ScatterplotLayer` render/pick both routes and H3 cells in `web/src/main.ts` | Desktop/mobile WebGL journeys render; rejected input preserves existing layer | Animated comparative route surface disappears |
| [Apache Arrow Rust](https://github.com/apache/arrow-rs) + [Arrow JS](https://github.com/apache/arrow-js) | Apache Software Foundation | Apache-2.0 | Rust 60.2.0 `5d46410e46b2f5c09fc5dbdef856efcc28541c85`; JS 21.2.0 `04ced72ce03d619836bb8a5445601114a67cbbc3` | Rust creates route IPC in `src/lib.rs`; JS decodes only in `web/src/contract.ts` | Rust/JS round-trip passes; corrupt IPC rejects with no JSON semantic fallback | Typed Rust-to-view route contract disappears |
| [MapLibre GL JS](https://github.com/maplibre/maplibre-gl-js) | MapLibre Organization | BSD-3-Clause | 6.21.0, `1c43feb97a909379160d7310643d67e79bb81780` | Token-free local WebGL venue camera/pan/zoom in `web/src/main.ts` | Production browser map renders on desktop/mobile; worker failure is visible | Navigable venue canvas disappears |

The quota organizations are Uber, OpenJS and Apache; MapLibre is an additional
substantive supporting project. All first-party Shadebound material is MIT;
third-party notices and licenses remain their own.

## Official Ruvnet integrations

| Project | Maintainer | License | Pinned revision | Concrete runtime role and source execution | Tested success / rejection | Capability lost if removed |
|---|---|---|---|---|---|---|
| [worldgraph](https://github.com/ruvnet/worldgraph) | Ruvnet | MIT OR Apache-2.0 | `48465cc6e5c244f885ea652a89c138d5e58abd3e` | Exact git dependency; `src/lib.rs` executes `WorldGraph`, `WorldId`, typed room/zone/doorway nodes, semantic provenance, schema snapshot and restore | Snapshot replay succeeds; schema 999 rejects | Stable venue identity, provenance and deterministic replay disappear |
| [ruv-drone](https://github.com/ruvnet/ruv-drone) | Ruvnet | Apache-2.0 | `1e10f44def930d797352a3ccc504438d33e0b618` | Root-executed source-derived adapter in `src/integrations/ruv_drone_apf.rs`, drift-checked against the separately tested `vendor/ruv-drone-rrt-apf` snapshot; `src/lib.rs` executes twelve seeded candidates | Repulsion/detour succeeds; blocked direct fallback rejects | Obstacle-aware candidate generation disappears |

![WorldGraph typed topology](docs/assets/01-worldgraph-topology.svg)

![RRT-APF detour](docs/assets/02-apf-detour.svg)

## How it works

1. Rust validates the bounded request and builds a typed WorldGraph venue.
2. The shortest baseline remains visible, including its blocked-zone breach.
3. The pinned ruv-drone adapter generates twelve deterministic APF candidates.
4. Twelve separate calibration fixtures freeze conformal radii for noise, heat,
   and crowd. A route passes only if every upper bound, clearance, step-free and
   distance requirement passes.
5. Rust ranks supported routes by minimum normalized safety margin, then
   distance and stable ID. If none pass, it abstains and the browser preserves
   the last accepted route.
6. Rust emits Arrow IPC rows, a versioned WorldGraph snapshot and a SHA-256
   receipt. Refresh restores the request and revalidates the receipt in Rust.

![Separate non-fungible ledgers](docs/assets/03-separate-ledgers.svg)

![Conformal support and exact replay](docs/assets/04-conformal-replay.svg)

The objective is feasibility under separate upper bounds, not a blended comfort
score. With `K` candidates, `S` segments and `L` ledgers, evaluation is
`O(K×S×L)`; the naive RRT nearest-node/obstacle expansion is `O(I×N×O)`.

## Held-out frontier result

The preregistration in `evidence/frontier-preregistration.json` separates 12
calibration seeds from 30 held-out seeds and six deliberately infeasible cases.

| Measure | Frozen gate | Held-out result |
|---|---:|---:|
| Candidate violation rate | ≤ 10% | **0%** |
| Improvement vs shortest baseline | ≥ 30 points | **100 points** |
| Supported-route completion | ≥ 90% | **100%** |
| Median distance overhead | ≤ 25% | **3.56%** |
| False-safe infeasible fixtures | 0 | **0** |
| Replay mismatches | 0 | **0** |

These are authored synthetic mechanism fixtures, not evidence of real visitor
comfort, accessibility, crowd accuracy, or safety.

## Architecture

```text
controls / localStorage plumbing (strict TypeScript)
                 │ request JSON
                 ▼
Rust/WASM validation → WorldGraph snapshot → seeded RRT-APF candidates
                 │                         → conformal ledger conjunction
                 └──── Arrow IPC + summary + receipt ────┐
                                                         ▼
                         Arrow JS → deck.gl / H3 / MapLibre presentation
```

Rust owns all models, validation, decisions, algorithms, provenance,
persistence/export semantics, integrations and receipts. TypeScript renders and
handles accessible interaction. WASM or Arrow failure is explicit; there is no
TypeScript semantic fallback. See `docs/ADR-001-shadebound.md`.

## Run and verify

Requirements: Rust 1.88, Node 22, `wasm-pack` 0.13.1, `cargo-audit`, Chromium for
Playwright, `xmllint`, and `rg`.

```bash
npm ci
npm run dev
```

The one fixed validation command is:

```bash
./scripts/validate.sh
```

It runs formatting, warning-denied all-target/all-feature Clippy, all-feature
tests, release/docs/package, forbidden-unsafe scan, RustSec, frozen frontend
install, fresh WASM, strict typecheck/lint/tests/build, production audit,
contract drift, held-out benchmark, six desktop/mobile browser journeys, SVG
XML checks and the language inventory.

## Language inventory

Reproducible with `./scripts/language-inventory.sh`:

- Rust production: 1,075 lines; Rust tests: 100; Rust evidence: 10; vendored
  Ruvnet adapter: 181 plus 30 vendored test lines.
- TypeScript presentation/transport: 284 lines; TypeScript tests: 169;
  TypeScript tooling: 47; presentation CSS: 49.
- handwritten runtime JavaScript: 0 files / 0 lines.
- generated bindings: 221 lines; generated WASM: 790,913 bytes.
- fixtures: 589 lines; documentation: 295 lines.
- domain and functional logic excluding presentation: **100% Rust**.

## Privacy, security and recovery

Inputs are finite and bounded; labels are capped at 80 bytes and seeds at
9,999,999. The sample has no external tile, venue or telemetry request.
Evidence kinds remain observed/authored/inferred/predicted with timestamps and
assumptions. Only Rust-accepted requests and receipts enter localStorage.
Invalid JSON, out-of-range input, unsupported WorldGraph schemas, blocked APF
fallbacks and corrupt Arrow reject without replacing accepted state. Reduced
motion, focus visibility, keyboard controls, semantic labels and responsive
desktop/mobile layouts are included.

## Limits and non-claims

APF can miss narrow passages or settle in local minima. Authored fields can be
wrong or stale; coordinate registration and distribution shift can invalidate
the conformal envelope. The built-in venue is a bounded demonstration, not a
live data source. Shadebound is not accessibility certification,
emergency-egress planning, medical advice, live crowd prediction, a real-time
safety system, or proof that a route will feel comfortable.

![Shadebound mobile route rehearsal](docs/screenshots/mobile.png)

## License

Shadebound is released under the [MIT License](LICENSE). Copyright © 2026
Nicholas Ruest. Third-party dependencies retain their original licenses.
