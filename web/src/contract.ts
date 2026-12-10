import { tableFromIPC } from 'apache-arrow';

export interface LedgerMetric {
  id: string;
  value: number;
  conformal_radius: number;
  upper: number;
  limit: number;
  passes: boolean;
  provenance: { kind: string; source_id: string; observed_at: string; assumption: string | null };
}

export interface RouteSummary {
  route_id: string;
  label: string;
  distance_m: number;
  overhead_pct: number;
  step_free: boolean;
  blocked_intersections: number;
  safety_margin: number;
  ledgers: LedgerMetric[];
}

export interface RequestModel {
  visitor_label: string;
  limits: { noise: number; heat: number; crowd: number; max_distance_overhead_pct: number; step_free: boolean };
  seed: number;
  time_window: string;
}

export interface Analysis {
  schema_version: number;
  request: RequestModel;
  venue_name: string;
  venue_origin: [number, number];
  baseline: RouteSummary;
  selected: RouteSummary | null;
  abstention: string | null;
  support_coverage: number;
  calibration_fixture_count: number;
  calibration_radii: [number, number, number];
  receipt: string;
  arrow_ipc_base64: string;
  worldgraph_snapshot_base64: string;
  integrations: {
    worldgraph_revision: string;
    worldgraph_schema_version: number;
    worldgraph_snapshot_sha256: string;
    worldgraph_nodes: number;
    ruv_drone_revision: string;
    apf_candidates: number;
    apf_rejections: number;
    arrow_rows: number;
  };
  non_claims: string[];
}

export type Envelope = { ok: true; data: Analysis } | { ok: false; error: { code: string; message: string } };
export interface RoutePoint { routeId: string; index: number; x: number; y: number; baseline: boolean }

export function decodeArrow(base64: string): RoutePoint[] {
  const raw = atob(base64);
  const bytes = Uint8Array.from(raw, (character) => character.charCodeAt(0));
  const table = tableFromIPC(bytes);
  const routeIds = table.getChild('route_id');
  const indexes = table.getChild('point_index');
  const xs = table.getChild('x_m');
  const ys = table.getChild('y_m');
  const baselines = table.getChild('is_baseline');
  if (!routeIds || !indexes || !xs || !ys || !baselines) throw new Error('Arrow contract is missing required columns.');
  const points: RoutePoint[] = [];
  for (let row = 0; row < table.numRows; row += 1) {
    const routeId = routeIds.get(row);
    const index = indexes.get(row);
    const x = xs.get(row);
    const y = ys.get(row);
    const baseline = baselines.get(row);
    if (typeof routeId !== 'string' || typeof index !== 'number' || typeof x !== 'number' || typeof y !== 'number' || typeof baseline !== 'boolean') {
      throw new Error(`Arrow row ${row} violates the route contract.`);
    }
    points.push({ routeId, index, x, y, baseline });
  }
  return points;
}

export function groupRoutes(points: RoutePoint[]): Map<string, RoutePoint[]> {
  const grouped = new Map<string, RoutePoint[]>();
  for (const point of points) {
    const route = grouped.get(point.routeId) ?? [];
    route.push(point);
    grouped.set(point.routeId, route);
  }
  for (const route of grouped.values()) route.sort((left, right) => left.index - right.index);
  return grouped;
}
