# Upstream provenance

This bounded adapter is derived from `ruvnet/ruv-drone`'s
`src/planning/rrt_apf.rs` at revision
`1e10f44def930d797352a3ccc504438d33e0b618` (Apache-2.0).

Changes: deterministic xorshift RNG, two-dimensional bounded venue coordinates,
finite iteration/input limits, explicit circular obstacle radii, and rejection
of the upstream direct-line fallback whenever that segment intersects a blocked
zone. It retains the upstream RRT nearest-node expansion, goal bias, APF
repulsion, parent tracing, and explicit fallback shape.
