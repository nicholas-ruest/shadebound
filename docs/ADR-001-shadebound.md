# ADR-001: Rust-owned, non-fungible gentle-route rehearsal

## Status

Accepted for the 2026-12-09 candidate.

## Context and customer interface

A library, museum, school, or civic visitor may need a route that respects
several personal limits at once. A shortest-path score can hide a serious
breach by averaging it against a good result elsewhere. Shadebound accepts a
bounded local venue fixture, personal ceilings, a time window and seed. It
returns a shortest baseline, one supported candidate or an abstention, separate
ledger evidence, an Arrow route stream, a versioned WorldGraph snapshot and a
deterministic receipt.

## Decision and invariants

Rust/WASM owns parsing, bounds, identities, WorldGraph construction and replay,
APF candidate generation, route exposure, conformal radii, threshold decisions,
ranking, abstention, Arrow IPC and receipts. TypeScript owns controls,
localStorage plumbing, accessibility and rendering only.

- Noise, heat, crowd and step-free access never offset one another.
- A route is supported only if every hard ledger passes and no blocked zone is
  crossed; safety margin ranks feasible routes and distance breaks later ties.
- Observed, authored, inferred and predicted evidence remain tagged.
- Failed input and corrupt Arrow preserve the last accepted display and receipt.
- A blocked ruv-drone direct fallback is rejected.
- WASM failure is explicit; TypeScript has no semantic fallback.
- Inputs are bounded to a small built-in venue, 80-byte label, finite
  0–100 limits, and seed at most 9,999,999.

## Provenance, privacy and security

WorldGraph revision `48465cc…` supplies stable IDs, typed ENU rooms/zones/
doorways, semantic provenance and deterministic snapshots. The ruv-drone
adapter is derived from revision `1e10f44…` and records its modifications.
The sample is authored/synthetic and carries fixed timestamps. No personal
location, account, camera, microphone or network data is required. localStorage
contains only a Rust-validated request and receipt; restore re-runs Rust and
must reproduce the receipt. Remote assets and unbounded imports are absent.

## Frontier mechanism

For each ledger `j`, twelve calibration residuals freeze an upper conformal
radius `q_j = quantile_ceiling(1-alpha, observed-predicted)`. Each route uses
`upper_j = exposure_j + q_j`. Feasibility is the conjunction of each upper
bound, blocked-zone clearance, step-free requirement and distance-overhead
bound. Complexity is `O(I*N*O)` for naive RRT nearest-node/obstacle expansion,
`O(K*S*L)` for candidate evaluation and linear Arrow serialization.

Failure modes include APF local minima, narrow passages, authored field error,
coordinate-registration error, stale observations, distribution shift and
threshold infeasibility. Conformal coverage can fail after shift.

## Alternatives

- Weighted sums were rejected because they permit cross-ledger cancellation.
- TypeScript pathfinding was rejected because it duplicates Rust semantics.
- A live venue-data service was rejected to keep the public demo private,
  no-login and reproducible.
- A direct-line fallback was rejected when it intersects any blocked zone.

## Acceptance criteria and non-claims

Thirty held-out seeds must meet the frozen thresholds in
`evidence/frontier-preregistration.json`; six deliberately infeasible fixtures
must produce zero false-safe routes; exact request replay must match receipts.
The product is not accessibility certification, emergency-egress planning,
live crowd prediction, medical advice, a real-time safety system, or proof that
a route will feel comfortable.
