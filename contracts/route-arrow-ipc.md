# Route Arrow IPC contract v1

Rust emits one Arrow IPC stream batch with five non-null columns in order:
`route_id: Utf8`, `point_index: UInt32`, `x_m: Float64`, `y_m: Float64`, and
`is_baseline: Boolean`. Apache Arrow JS decodes this stream for rendering only.
Missing/corrupt columns fail visibly; there is no JSON route-semantic fallback.

The Rust JSON envelope carries summaries, provenance, receipt and a base64
WorldGraph snapshot. TypeScript cannot recalculate route validity or ledgers.
