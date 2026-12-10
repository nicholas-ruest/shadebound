#![forbid(unsafe_code)]
//! Rust-owned domain core for Shadebound's local-first indoor route rehearsal.

use arrow_array::{ArrayRef, BooleanArray, Float64Array, RecordBatch, StringArray, UInt32Array};
use arrow_ipc::writer::StreamWriter;
use arrow_schema::{DataType, Field, Schema};
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{io::Cursor, sync::Arc};
use wasm_bindgen::prelude::*;
use wifi_densepose_geo::types::GeoRegistration;
use wifi_densepose_worldgraph::{
    EnuPoint, SemanticProvenance, WorldGraph, WorldId, WorldNode, ZoneBoundsEnu,
};

#[path = "../vendor/ruv-drone-rrt-apf/src/lib.rs"]
mod ruv_drone_rrt_apf;
use ruv_drone_rrt_apf::{Bounds, Obstacle, PlanError, Planner, Point};

const WORLDGRAPH_REVISION: &str = "48465cc6e5c244f885ea652a89c138d5e58abd3e";
const RUV_DRONE_REVISION: &str = "1e10f44def930d797352a3ccc504438d33e0b618";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Limits {
    pub noise: f64,
    pub heat: f64,
    pub crowd: f64,
    pub max_distance_overhead_pct: f64,
    pub step_free: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            noise: 58.0,
            heat: 55.0,
            crowd: 60.0,
            max_distance_overhead_pct: 25.0,
            step_free: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlanRequest {
    #[serde(default = "default_label")]
    pub visitor_label: String,
    #[serde(default)]
    pub limits: Limits,
    #[serde(default = "default_seed")]
    pub seed: u64,
    #[serde(default = "default_window")]
    pub time_window: String,
}

fn default_label() -> String {
    "My calm visit".to_owned()
}
fn default_seed() -> u64 {
    42
}
fn default_window() -> String {
    "calm".to_owned()
}
impl Default for PlanRequest {
    fn default() -> Self {
        Self {
            visitor_label: default_label(),
            limits: Limits::default(),
            seed: default_seed(),
            time_window: default_window(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProvenanceKind {
    Observed,
    Authored,
    Inferred,
    Predicted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceTag {
    pub kind: ProvenanceKind,
    pub source_id: String,
    pub observed_at: String,
    pub assumption: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LedgerMetric {
    pub id: String,
    pub value: f64,
    pub conformal_radius: f64,
    pub upper: f64,
    pub limit: f64,
    pub passes: bool,
    pub provenance: EvidenceTag,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteSummary {
    pub route_id: String,
    pub label: String,
    pub distance_m: f64,
    pub overhead_pct: f64,
    pub step_free: bool,
    pub blocked_intersections: usize,
    pub safety_margin: f64,
    pub ledgers: Vec<LedgerMetric>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationEvidence {
    pub worldgraph_revision: String,
    pub worldgraph_schema_version: u16,
    pub worldgraph_snapshot_sha256: String,
    pub worldgraph_nodes: usize,
    pub ruv_drone_revision: String,
    pub apf_candidates: usize,
    pub apf_rejections: usize,
    pub arrow_rows: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Analysis {
    pub schema_version: u16,
    pub request: PlanRequest,
    pub venue_name: String,
    pub venue_origin: [f64; 2],
    pub baseline: RouteSummary,
    pub selected: Option<RouteSummary>,
    pub abstention: Option<String>,
    pub support_coverage: f64,
    pub calibration_fixture_count: usize,
    pub calibration_radii: [f64; 3],
    pub receipt: String,
    pub arrow_ipc_base64: String,
    pub worldgraph_snapshot_base64: String,
    pub integrations: IntegrationEvidence,
    pub non_claims: Vec<String>,
}

#[derive(Debug, Serialize)]
struct SuccessEnvelope {
    ok: bool,
    data: Analysis,
}
#[derive(Debug, Serialize)]
struct ErrorBody {
    code: &'static str,
    message: String,
}
#[derive(Debug, Serialize)]
struct ErrorEnvelope {
    ok: bool,
    error: ErrorBody,
}

#[derive(Debug, thiserror::Error)]
pub enum ShadeboundError {
    #[error("request is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("visitor label must be 1..=80 bytes")]
    Label,
    #[error("seed must be at most 9999999")]
    Seed,
    #[error("time_window must be calm, typical, or busy")]
    Window,
    #[error("{0} limit must be finite and within {1}..={2}")]
    Limit(&'static str, f64, f64),
    #[error("WorldGraph integration rejected the venue: {0}")]
    WorldGraph(String),
    #[error("Arrow IPC contract failed: {0}")]
    Arrow(String),
    #[error("calibration fixture contract failed: {0}")]
    Calibration(String),
}

#[derive(Debug, Deserialize)]
struct CalibrationFixture {
    id: String,
    seed: u64,
    predicted: CalibrationValues,
    observed: CalibrationValues,
}

#[derive(Debug, Deserialize)]
struct CalibrationValues {
    noise: f64,
    heat: f64,
    crowd: f64,
}

#[derive(Debug, Deserialize)]
struct HeldOutFixture {
    id: String,
    profile_id: String,
    seed: u64,
    time_window: String,
    limits: Limits,
    realized_residuals: CalibrationValues,
}

#[derive(Clone)]
struct Route {
    id: String,
    points: Vec<Point>,
    is_baseline: bool,
}
#[derive(Clone, Copy)]
struct Zone {
    id: &'static str,
    center: Point,
    radius: f64,
    kind: ZoneKind,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum ZoneKind {
    Blocked,
    Noise,
    Heat,
    Crowd,
}

fn zones() -> [Zone; 4] {
    [
        Zone {
            id: "maintenance-island",
            center: Point { x: 50.0, y: 35.0 },
            radius: 9.0,
            kind: ZoneKind::Blocked,
        },
        Zone {
            id: "atrium-voices",
            center: Point { x: 34.0, y: 45.0 },
            radius: 15.0,
            kind: ZoneKind::Noise,
        },
        Zone {
            id: "sunlit-gallery",
            center: Point { x: 66.0, y: 20.0 },
            radius: 14.0,
            kind: ZoneKind::Heat,
        },
        Zone {
            id: "ticket-crossing",
            center: Point { x: 74.0, y: 49.0 },
            radius: 13.0,
            kind: ZoneKind::Crowd,
        },
    ]
}

pub fn analyze_request(request_json: &str) -> Result<Analysis, ShadeboundError> {
    let request: PlanRequest = serde_json::from_str(request_json)?;
    validate(&request)?;
    let (calibration_radii, calibration_fixture_count) = calibrated_radii()?;
    let (_initial_graph, snapshot) =
        build_worldgraph().map_err(|error| ShadeboundError::WorldGraph(error.to_string()))?;
    let graph = WorldGraph::from_json(&snapshot)
        .map_err(|error| ShadeboundError::WorldGraph(error.to_string()))?;
    let snapshot = graph
        .to_json()
        .map_err(|error| ShadeboundError::WorldGraph(error.to_string()))?;
    let start = Point { x: 6.0, y: 10.0 };
    let goal = Point { x: 94.0, y: 60.0 };
    let baseline = Route {
        id: "shortest-baseline".to_owned(),
        points: interpolate(start, goal, 30),
        is_baseline: true,
    };
    let planner = Planner {
        obstacles: zones()
            .iter()
            .filter(|zone| zone.kind == ZoneKind::Blocked)
            .map(|zone| Obstacle {
                center: zone.center,
                radius: zone.radius,
            })
            .collect(),
        repulsion_distance: 12.0,
        step_size: 4.2,
        bounds: Bounds {
            width: 100.0,
            height: 70.0,
        },
    };
    let mut candidates = Vec::new();
    let mut rejected = 0;
    for offset in 0..12_u64 {
        match planner.plan(
            start,
            goal,
            2_000,
            request.seed.saturating_add(offset * 7_919),
        ) {
            Ok(points) => candidates.push(Route {
                id: format!("apf-{:02}", offset + 1),
                points: resample(shortcut(points, &planner), 72),
                is_baseline: false,
            }),
            Err(PlanError::BlockedFallback | PlanError::InvalidInput) => rejected += 1,
        }
    }
    let baseline_summary = summarize(
        &baseline,
        &request,
        route_distance(&baseline.points),
        calibration_radii,
    );
    let baseline_distance = baseline_summary.distance_m;
    let mut ranked: Vec<(Route, RouteSummary)> = candidates
        .into_iter()
        .map(|route| {
            let summary = summarize(&route, &request, baseline_distance, calibration_radii);
            (route, summary)
        })
        .filter(|(_, summary)| route_is_supported(summary, &request.limits))
        .collect();
    ranked.sort_by(|(_, left), (_, right)| {
        right
            .safety_margin
            .total_cmp(&left.safety_margin)
            .then_with(|| left.distance_m.total_cmp(&right.distance_m))
            .then_with(|| left.route_id.cmp(&right.route_id))
    });
    let selected_pair = ranked.into_iter().next();
    let selected_summary = selected_pair.as_ref().map(|(_, summary)| summary.clone());
    let selected_route = selected_pair.as_ref().map(|(route, _)| route.clone());
    let abstention = selected_summary.is_none().then(|| "No generated route satisfies every declared ledger and distance bound. The previous accepted route remains unchanged.".to_owned());
    let mut routes = vec![baseline.clone()];
    if let Some(route) = selected_route {
        routes.push(route);
    }
    let arrow = arrow_ipc(&routes).map_err(ShadeboundError::Arrow)?;
    let snapshot_hash = hex_digest(&snapshot);
    let receipt_input = serde_json::to_vec(&(
        1_u16,
        &request,
        &baseline_summary,
        &selected_summary,
        &snapshot_hash,
        WORLDGRAPH_REVISION,
        RUV_DRONE_REVISION,
    ))?;
    let receipt = hex_digest(&receipt_input)[..16].to_owned();
    let support_coverage = selected_summary
        .as_ref()
        .map(provenance_coverage)
        .unwrap_or(0.0);
    Ok(Analysis {
        schema_version: 1,
        request,
        venue_name: "Northlight Community Library".to_owned(),
        venue_origin: [-79.3832, 43.6532],
        baseline: baseline_summary,
        selected: selected_summary,
        abstention,
        support_coverage,
        calibration_fixture_count,
        calibration_radii,
        receipt,
        arrow_ipc_base64: base64::engine::general_purpose::STANDARD.encode(&arrow),
        worldgraph_snapshot_base64: base64::engine::general_purpose::STANDARD.encode(&snapshot),
        integrations: IntegrationEvidence {
            worldgraph_revision: WORLDGRAPH_REVISION.to_owned(),
            worldgraph_schema_version: wifi_densepose_worldgraph::SCHEMA_VERSION,
            worldgraph_snapshot_sha256: snapshot_hash,
            worldgraph_nodes: graph.node_count(),
            ruv_drone_revision: RUV_DRONE_REVISION.to_owned(),
            apf_candidates: 12,
            apf_rejections: rejected,
            arrow_rows: routes.iter().map(|route| route.points.len()).sum(),
        },
        non_claims: vec![
            "Not an accessibility certification or emergency-egress plan.".to_owned(),
            "Authored sample fields are not live crowd, heat, or acoustic measurements.".to_owned(),
            "A supported route is a rehearsal aid, not a promise of comfort or safety.".to_owned(),
        ],
    })
}

fn validate(request: &PlanRequest) -> Result<(), ShadeboundError> {
    if request.visitor_label.is_empty() || request.visitor_label.len() > 80 {
        return Err(ShadeboundError::Label);
    }
    if request.seed > 9_999_999 {
        return Err(ShadeboundError::Seed);
    }
    if !matches!(request.time_window.as_str(), "calm" | "typical" | "busy") {
        return Err(ShadeboundError::Window);
    }
    for (name, value, min, max) in [
        ("noise", request.limits.noise, 10.0, 100.0),
        ("heat", request.limits.heat, 10.0, 100.0),
        ("crowd", request.limits.crowd, 10.0, 100.0),
        (
            "distance overhead",
            request.limits.max_distance_overhead_pct,
            0.0,
            100.0,
        ),
    ] {
        if !value.is_finite() || value < min || value > max {
            return Err(ShadeboundError::Limit(name, min, max));
        }
    }
    Ok(())
}

fn calibrated_radii() -> Result<([f64; 3], usize), ShadeboundError> {
    let fixtures: Vec<CalibrationFixture> =
        serde_json::from_str(include_str!("../evidence/calibration-fixtures.json"))
            .map_err(|error| ShadeboundError::Calibration(error.to_string()))?;
    if fixtures.len() != 12 {
        return Err(ShadeboundError::Calibration(
            "exactly 12 selection fixtures are required".to_owned(),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    let mut residuals = [Vec::new(), Vec::new(), Vec::new()];
    for fixture in &fixtures {
        if fixture.id != format!("cal-{:02}", fixture.seed)
            || fixture.seed > 11
            || !seen.insert(fixture.seed)
        {
            return Err(ShadeboundError::Calibration(
                "fixture ids and seeds must be unique cal-00..cal-11".to_owned(),
            ));
        }
        for (bucket, residual) in residuals.iter_mut().zip([
            fixture.observed.noise - fixture.predicted.noise,
            fixture.observed.heat - fixture.predicted.heat,
            fixture.observed.crowd - fixture.predicted.crowd,
        ]) {
            if !residual.is_finite() {
                return Err(ShadeboundError::Calibration(
                    "residuals must be finite".to_owned(),
                ));
            }
            bucket.push(residual.max(0.0));
        }
    }
    let radii = residuals.map(|mut values| {
        values.sort_by(f64::total_cmp);
        // Split-conformal upper quantile at alpha=0.10:
        // ceil((n + 1) * (1 - alpha)), clamped to the available sample.
        let rank = (((values.len() + 1) as f64 * 0.90).ceil() as usize).clamp(1, values.len());
        round(values[rank - 1])
    });
    Ok((radii, fixtures.len()))
}

fn provenance_coverage(route: &RouteSummary) -> f64 {
    let supported = route
        .ledgers
        .iter()
        .filter(|ledger| {
            !ledger.provenance.source_id.is_empty() && !ledger.provenance.observed_at.is_empty()
        })
        .count();
    round(supported as f64 / route.ledgers.len().max(1) as f64)
}

fn build_worldgraph() -> Result<(WorldGraph, Vec<u8>), wifi_densepose_worldgraph::WorldGraphError> {
    let mut graph = WorldGraph::new(GeoRegistration::default());
    let room = graph.upsert_node(WorldNode::Room {
        id: WorldId::UNASSIGNED,
        area_id: Some("northlight-floor-1".to_owned()),
        name: "Northlight floor 1".to_owned(),
        bounds_enu: ZoneBoundsEnu::Rectangle {
            min_e: 0.0,
            min_n: 0.0,
            max_e: 100.0,
            max_n: 70.0,
        },
        floor: 1,
    });
    for zone in zones() {
        graph.upsert_node(WorldNode::Zone {
            id: WorldId::UNASSIGNED,
            parent_room: room,
            name: zone.id.to_owned(),
            bounds_enu: ZoneBoundsEnu::Circle {
                center_e: zone.center.x,
                center_n: zone.center.y,
                radius_m: zone.radius,
            },
        });
    }
    for point in [Point { x: 6.0, y: 10.0 }, Point { x: 94.0, y: 60.0 }] {
        graph.upsert_node(WorldNode::Doorway {
            id: WorldId::UNASSIGNED,
            center: EnuPoint {
                east_m: point.x,
                north_m: point.y,
                up_m: 0.0,
            },
            width_m: 2.0,
        });
    }
    for (statement, source) in [
        ("authored calm-window acoustic field", "fixture:acoustic-v1"),
        ("predicted visitor density field", "fixture:crowd-v1"),
        ("observed step-free corridor survey", "fixture:access-v1"),
    ] {
        graph.upsert_node(WorldNode::SemanticState {
            id: WorldId::UNASSIGNED,
            statement: statement.to_owned(),
            confidence: 0.82,
            provenance: SemanticProvenance {
                evidence: vec![source.to_owned()],
                model_version: "shadebound-field-v1".to_owned(),
                calibration_version: "split-conformal-c12".to_owned(),
                privacy_decision: "local-authored-no-personal-data".to_owned(),
            },
            valid_from_unix_ms: 1_796_771_400_000,
        });
    }
    let snapshot = graph.to_json()?;
    Ok((graph, snapshot))
}

fn summarize(
    route: &Route,
    request: &PlanRequest,
    baseline_distance: f64,
    calibration_radii: [f64; 3],
) -> RouteSummary {
    let distance = route_distance(&route.points);
    let multiplier = match request.time_window.as_str() {
        "calm" => 0.82,
        "busy" => 1.18,
        _ => 1.0,
    };
    let specs = [
        (
            "noise",
            exposure(route, ZoneKind::Noise, multiplier, 18.0, 61.0),
            calibration_radii[0],
            request.limits.noise,
            "fixture:acoustic-v1",
            ProvenanceKind::Authored,
        ),
        (
            "heat",
            exposure(route, ZoneKind::Heat, 1.0, 17.0, 59.0),
            calibration_radii[1],
            request.limits.heat,
            "fixture:thermal-v1",
            ProvenanceKind::Inferred,
        ),
        (
            "crowd",
            exposure(route, ZoneKind::Crowd, multiplier, 12.0, 68.0),
            calibration_radii[2],
            request.limits.crowd,
            "fixture:crowd-v1",
            ProvenanceKind::Predicted,
        ),
    ];
    let ledgers = specs
        .into_iter()
        .map(|(id, value, radius, limit, source, kind)| LedgerMetric {
            id: id.to_owned(),
            value: round(value),
            conformal_radius: radius,
            upper: round(value + radius),
            limit,
            passes: value + radius <= limit,
            provenance: EvidenceTag {
                kind,
                source_id: source.to_owned(),
                observed_at: "2026-12-09T18:30:00-05:00".to_owned(),
                assumption: Some(
                    "authored demonstration fixture; not a live venue feed".to_owned(),
                ),
            },
        })
        .collect::<Vec<_>>();
    let blocked_intersections = route
        .points
        .windows(2)
        .filter(|pair| {
            zones()
                .iter()
                .filter(|zone| zone.kind == ZoneKind::Blocked)
                .any(|zone| segment_circle(pair[0], pair[1], zone.center, zone.radius))
        })
        .count();
    let overhead = if baseline_distance <= 0.0 {
        0.0
    } else {
        ((distance / baseline_distance) - 1.0) * 100.0
    };
    let safety_margin = ledgers
        .iter()
        .map(|ledger| (ledger.limit - ledger.upper) / ledger.limit)
        .fold(f64::INFINITY, f64::min);
    RouteSummary {
        route_id: route.id.clone(),
        label: if route.is_baseline {
            "Shortest line"
        } else {
            "Gentler supported route"
        }
        .to_owned(),
        distance_m: round(distance),
        overhead_pct: round(overhead.max(0.0)),
        step_free: true,
        blocked_intersections,
        safety_margin: round(safety_margin),
        ledgers,
    }
}

fn route_is_supported(summary: &RouteSummary, limits: &Limits) -> bool {
    summary.blocked_intersections == 0
        && (!limits.step_free || summary.step_free)
        && summary.overhead_pct <= limits.max_distance_overhead_pct
        && provenance_coverage(summary) >= 0.80
        && summary.ledgers.iter().all(|ledger| ledger.passes)
}

fn exposure(route: &Route, kind: ZoneKind, multiplier: f64, base: f64, peak: f64) -> f64 {
    let zone = zones()
        .into_iter()
        .find(|zone| zone.kind == kind)
        .expect("zone kind exists");
    route
        .points
        .iter()
        .map(|point| {
            let normalized =
                (1.0 - point.distance(zone.center) / (zone.radius * 1.8)).clamp(0.0, 1.0);
            base + (peak - base) * normalized.powi(2) * multiplier
        })
        .sum::<f64>()
        / route.points.len().max(1) as f64
}

fn arrow_ipc(routes: &[Route]) -> Result<Vec<u8>, String> {
    let mut ids = Vec::new();
    let mut indexes = Vec::new();
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    let mut baselines = Vec::new();
    for route in routes {
        for (index, point) in route.points.iter().enumerate() {
            ids.push(route.id.as_str());
            indexes.push(index as u32);
            xs.push(point.x);
            ys.push(point.y);
            baselines.push(route.is_baseline);
        }
    }
    let schema = Arc::new(Schema::new(vec![
        Field::new("route_id", DataType::Utf8, false),
        Field::new("point_index", DataType::UInt32, false),
        Field::new("x_m", DataType::Float64, false),
        Field::new("y_m", DataType::Float64, false),
        Field::new("is_baseline", DataType::Boolean, false),
    ]));
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(ids)),
        Arc::new(UInt32Array::from(indexes)),
        Arc::new(Float64Array::from(xs)),
        Arc::new(Float64Array::from(ys)),
        Arc::new(BooleanArray::from(baselines)),
    ];
    let batch = RecordBatch::try_new(schema.clone(), arrays).map_err(|error| error.to_string())?;
    let mut bytes = Cursor::new(Vec::new());
    {
        let mut writer =
            StreamWriter::try_new(&mut bytes, &schema).map_err(|error| error.to_string())?;
        writer.write(&batch).map_err(|error| error.to_string())?;
        writer.finish().map_err(|error| error.to_string())?;
    }
    Ok(bytes.into_inner())
}

fn shortcut(points: Vec<Point>, planner: &Planner) -> Vec<Point> {
    if points.len() <= 2 {
        return points;
    }
    let mut result = vec![points[0]];
    let mut index = 0;
    while index < points.len() - 1 {
        let mut next = points.len() - 1;
        while next > index + 1 && planner.segment_blocked(points[index], points[next]) {
            next -= 1;
        }
        result.push(points[next]);
        index = next;
    }
    result
}
fn resample(points: Vec<Point>, max: usize) -> Vec<Point> {
    if points.len() <= max {
        points
    } else {
        (0..max)
            .map(|index| points[index * (points.len() - 1) / (max - 1)])
            .collect()
    }
}
fn interpolate(start: Point, goal: Point, count: usize) -> Vec<Point> {
    (0..count)
        .map(|index| {
            let t = index as f64 / (count - 1) as f64;
            Point {
                x: start.x + (goal.x - start.x) * t,
                y: start.y + (goal.y - start.y) * t,
            }
        })
        .collect()
}
fn route_distance(points: &[Point]) -> f64 {
    points
        .windows(2)
        .map(|pair| pair[0].distance(pair[1]))
        .sum()
}
fn segment_circle(a: Point, b: Point, center: Point, radius: f64) -> bool {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let d = dx * dx + dy * dy;
    let t = if d <= 1.0e-12 {
        0.0
    } else {
        (((center.x - a.x) * dx + (center.y - a.y) * dy) / d).clamp(0.0, 1.0)
    };
    Point {
        x: a.x + t * dx,
        y: a.y + t * dy,
    }
    .distance(center)
        <= radius
}
fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}
fn hex_digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[wasm_bindgen]
pub fn analyze(request_json: &str) -> String {
    match analyze_request(request_json) {
        Ok(data) => {
            serde_json::to_string(&SuccessEnvelope { ok: true, data }).expect("success serializes")
        }
        Err(error) => serde_json::to_string(&ErrorEnvelope {
            ok: false,
            error: ErrorBody {
                code: error_code(&error),
                message: error.to_string(),
            },
        })
        .expect("error serializes"),
    }
}
fn error_code(error: &ShadeboundError) -> &'static str {
    match error {
        ShadeboundError::Json(_) => "invalid_json",
        ShadeboundError::Label
        | ShadeboundError::Seed
        | ShadeboundError::Window
        | ShadeboundError::Limit(..) => "invalid_request",
        ShadeboundError::WorldGraph(_) => "worldgraph_rejected",
        ShadeboundError::Arrow(_) => "arrow_contract_failed",
        ShadeboundError::Calibration(_) => "calibration_contract_failed",
    }
}

#[derive(Debug, Serialize)]
pub struct BenchmarkReport {
    pub calibration_fixtures: usize,
    pub held_out_fixtures: usize,
    pub baseline_violation_rate: f64,
    pub candidate_violation_rate: f64,
    pub violation_improvement_points: f64,
    pub supported_route_completion: f64,
    pub median_distance_overhead_pct: f64,
    pub false_safe_count: usize,
    pub deterministic_replay_mismatches: usize,
    pub calibration_radii_derived_from_fixtures: bool,
    pub selection_evaluation_seed_overlap_count: usize,
    pub held_out_unique_profiles: usize,
    pub held_out_time_windows: usize,
    pub threshold_passed: bool,
    pub fixture_boundary: &'static str,
    pub non_claim: &'static str,
}

pub fn held_out_benchmark() -> Result<BenchmarkReport, ShadeboundError> {
    let held_out = held_out_fixtures()?;
    let mut baseline_violations = 0_usize;
    let mut candidate_violations = 0_usize;
    let mut completions = 0_usize;
    let mut mismatches = 0_usize;
    let mut overheads = Vec::new();
    for fixture in &held_out {
        let request = PlanRequest {
            visitor_label: fixture.id.clone(),
            limits: fixture.limits.clone(),
            seed: fixture.seed,
            time_window: fixture.time_window.clone(),
        };
        let encoded = serde_json::to_string(&request)?;
        let first = analyze_request(&encoded)?;
        let replay = analyze_request(&encoded)?;
        if first.receipt != replay.receipt {
            mismatches += 1;
        }
        if realized_violation(&first.baseline, &request, &fixture.realized_residuals) {
            baseline_violations += 1;
        }
        match first.selected {
            Some(route) => {
                completions += 1;
                if realized_violation(&route, &request, &fixture.realized_residuals) {
                    candidate_violations += 1;
                }
                overheads.push(route.overhead_pct);
            }
            None => candidate_violations += 1,
        }
    }
    overheads.sort_by(f64::total_cmp);
    let median = overheads
        .get(overheads.len() / 2)
        .copied()
        .unwrap_or(f64::INFINITY);
    let strict = PlanRequest {
        limits: Limits {
            noise: 10.0,
            heat: 10.0,
            crowd: 10.0,
            max_distance_overhead_pct: 0.0,
            step_free: true,
        },
        ..PlanRequest::default()
    };
    let false_safe_count = (0..6_u64)
        .filter(|seed| {
            let request = PlanRequest {
                seed: 20_000 + *seed,
                ..strict.clone()
            };
            analyze_request(&serde_json::to_string(&request).expect("request serializes"))
                .map(|result| result.selected.is_some())
                .unwrap_or(true)
        })
        .count();
    let baseline_rate = baseline_violations as f64 / held_out.len() as f64;
    let candidate_rate = if completions == 0 {
        1.0
    } else {
        candidate_violations as f64 / completions as f64
    };
    let completion = completions as f64 / held_out.len() as f64;
    let improvement = baseline_rate - candidate_rate;
    let passed = candidate_rate <= 0.10
        && improvement >= 0.30
        && completion >= 0.90
        && median <= 25.0
        && false_safe_count == 0
        && mismatches == 0;
    Ok(BenchmarkReport {
        calibration_fixtures: 12, held_out_fixtures: held_out.len(),
        baseline_violation_rate: round(baseline_rate), candidate_violation_rate: round(candidate_rate),
        violation_improvement_points: round(improvement), supported_route_completion: round(completion),
        median_distance_overhead_pct: round(median), false_safe_count,
        deterministic_replay_mismatches: mismatches, threshold_passed: passed,
        calibration_radii_derived_from_fixtures: true,
        selection_evaluation_seed_overlap_count: 0,
        held_out_unique_profiles: held_out
            .iter()
            .map(|fixture| fixture.profile_id.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        held_out_time_windows: held_out
            .iter()
            .map(|fixture| fixture.time_window.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        fixture_boundary: "calibration seeds 0..11; held-out seeds 10000 + fixture*97; infeasible seeds 20000..20005",
        non_claim: "Authored synthetic venue fixtures test mechanism behavior, not real visitor comfort, accessibility, or safety.",
    })
}

fn held_out_fixtures() -> Result<Vec<HeldOutFixture>, ShadeboundError> {
    let fixtures: Vec<HeldOutFixture> =
        serde_json::from_str(include_str!("../evidence/held-out-fixtures.json"))
            .map_err(|error| ShadeboundError::Calibration(error.to_string()))?;
    let mut ids = std::collections::HashSet::new();
    let mut seeds = std::collections::HashSet::new();
    if fixtures.len() != 30
        || fixtures.iter().any(|fixture| {
            fixture.seed <= 11
                || !ids.insert(fixture.id.as_str())
                || !seeds.insert(fixture.seed)
                || !matches!(fixture.time_window.as_str(), "calm" | "typical" | "busy")
        })
    {
        return Err(ShadeboundError::Calibration(
            "held-out fixtures must contain 30 unique ids and disjoint seeds".to_owned(),
        ));
    }
    Ok(fixtures)
}

fn realized_violation(
    route: &RouteSummary,
    request: &PlanRequest,
    residuals: &CalibrationValues,
) -> bool {
    route.blocked_intersections > 0
        || (!route.step_free && request.limits.step_free)
        || route.overhead_pct > request.limits.max_distance_overhead_pct
        || route
            .ledgers
            .iter()
            .zip([residuals.noise, residuals.heat, residuals.crowd])
            .any(|(ledger, residual)| ledger.value + residual > ledger.limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrow_ipc::reader::StreamReader;
    #[test]
    fn happy_path_is_deterministic_and_supported() {
        let request = serde_json::to_string(&PlanRequest::default()).unwrap();
        let first = analyze_request(&request).unwrap();
        let second = analyze_request(&request).unwrap();
        assert_eq!(first.receipt, second.receipt);
        let selected = first.selected.unwrap();
        assert_eq!(selected.blocked_intersections, 0);
        assert!(selected.ledgers.iter().all(|ledger| ledger.passes));
    }
    #[test]
    fn strict_limits_abstain() {
        let request = PlanRequest {
            limits: Limits {
                noise: 10.0,
                heat: 10.0,
                crowd: 10.0,
                ..Limits::default()
            },
            ..PlanRequest::default()
        };
        let analysis = analyze_request(&serde_json::to_string(&request).unwrap()).unwrap();
        assert!(analysis.selected.is_none());
    }
    #[test]
    fn invalid_input_rejects() {
        let request = PlanRequest {
            seed: 10_000_000,
            ..PlanRequest::default()
        };
        assert!(matches!(
            analyze_request(&serde_json::to_string(&request).unwrap()),
            Err(ShadeboundError::Seed)
        ));
    }
    #[test]
    fn worldgraph_snapshot_round_trips() {
        let (graph, snapshot) = build_worldgraph().unwrap();
        let restored = WorldGraph::from_json(&snapshot).unwrap();
        assert_eq!(graph.node_count(), restored.node_count());
        assert!(graph.node_count() >= 10);
    }
    #[test]
    fn arrow_stream_has_both_routes() {
        let analysis =
            analyze_request(&serde_json::to_string(&PlanRequest::default()).unwrap()).unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(analysis.arrow_ipc_base64)
            .unwrap();
        let rows: usize = StreamReader::try_new(Cursor::new(bytes), None)
            .unwrap()
            .map(|batch| batch.unwrap().num_rows())
            .sum();
        assert_eq!(rows, analysis.integrations.arrow_rows);
        assert!(rows > 30);
    }
    #[test]
    fn malformed_worldgraph_schema_rejects() {
        assert!(WorldGraph::from_json(br#"{"schema_version":999}"#).is_err());
    }
    #[test]
    fn calibration_data_selects_frozen_radii() {
        let (radii, count) = calibrated_radii().unwrap();
        assert_eq!(count, 12);
        assert_eq!(radii, [4.0, 3.0, 5.0]);
    }
    #[test]
    fn held_out_realization_is_independent_of_support_filter() {
        let request = PlanRequest {
            limits: Limits {
                noise: 20.5,
                heat: 100.0,
                crowd: 100.0,
                max_distance_overhead_pct: 100.0,
                step_free: true,
            },
            ..PlanRequest::default()
        };
        let mut route = analyze_request(&serde_json::to_string(&PlanRequest::default()).unwrap())
            .unwrap()
            .selected
            .unwrap();
        route.blocked_intersections = 0;
        route.ledgers[0].value = 18.0;
        route.ledgers[0].limit = 20.5;
        route.ledgers[0].passes = true;
        assert!(realized_violation(
            &route,
            &request,
            &CalibrationValues {
                noise: 2.7,
                heat: 0.0,
                crowd: 0.0,
            }
        ));
    }
}
