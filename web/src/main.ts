import { MapboxOverlay } from '@deck.gl/mapbox';
import { PathLayer, PolygonLayer, ScatterplotLayer } from '@deck.gl/layers';
import { cellToBoundary, latLngToCell } from 'h3-js';
import * as maplibregl from 'maplibre-gl';
import 'maplibre-gl/dist/maplibre-gl.css';
import './styles.css';
import initWasm, { analyze } from '../generated/shadebound.js';
import { decodeArrow, groupRoutes, type Analysis, type Envelope, type RequestModel } from './contract';

maplibregl.setWorkerUrl(new URL('maplibre-gl/dist/maplibre-gl-worker.mjs', import.meta.url).href);

const app = document.querySelector<HTMLDivElement>('#app')!;
app.innerHTML = `
  <header class="masthead">
    <div class="brand"><span class="brand-mark" aria-hidden="true">◒</span><span>Shadebound</span></div>
    <div class="status-chip" id="runtime-status"><span></span>Loading Rust route core</div>
  </header>
  <main id="planner">
    <section class="hero">
      <div class="eyebrow">A gentler way through</div>
      <h1>Rehearse the route<br><em>your limits can hold.</em></h1>
      <p>Compare the shortest line with a locally calculated route that never trades crowd, heat, noise, or step-free access against one another.</p>
    </section>
    <section class="workspace" aria-label="Indoor route planner">
      <form class="controls" id="controls">
        <div class="controls-head"><div><span class="kicker">Visit profile</span><h2>Northlight Library</h2></div><button type="button" class="text-button" id="reset">Reset sample</button></div>
        <label class="field">Visit label<input id="visitor-label" maxlength="80" value="My calm visit" required /></label>
        <label class="field">Time window<select id="time-window"><option value="calm">Calm · early opening</option><option value="typical">Typical · midday</option><option value="busy">Busy · programme change</option></select></label>
        <div class="limit" data-ledger="noise"><div><label for="noise">Noise ceiling</label><output id="noise-value">58</output></div><input id="noise" type="range" min="10" max="100" value="58" /></div>
        <div class="limit" data-ledger="heat"><div><label for="heat">Heat ceiling</label><output id="heat-value">55</output></div><input id="heat" type="range" min="10" max="100" value="55" /></div>
        <div class="limit" data-ledger="crowd"><div><label for="crowd">Crowd ceiling</label><output id="crowd-value">60</output></div><input id="crowd" type="range" min="10" max="100" value="60" /></div>
        <label class="field">Maximum extra distance<input id="overhead" type="number" min="0" max="100" value="25" /><span class="suffix">%</span></label>
        <label class="check"><input id="step-free" type="checkbox" checked /><span>Require a step-free route</span></label>
        <label class="field seed-field">Deterministic seed<input id="seed" type="number" min="0" value="42" /></label>
        <button class="primary" type="submit"><span>Plan my gentler route</span><span aria-hidden="true">→</span></button>
        <p class="privacy">Everything stays in this browser. No account, location feed, or uploaded floor plan.</p>
      </form>
      <div class="map-shell">
        <div class="map-toolbar">
          <div><span class="kicker">Route rehearsal</span><strong id="venue-name">Northlight Community Library</strong></div>
          <label class="toggle"><input id="support-cells" type="checkbox" checked /><span>H3 support cells</span></label>
        </div>
        <div id="map" role="img" aria-label="Interactive floor route map comparing shortest and gentler paths"></div>
        <div class="legend"><span><i class="line baseline"></i>Shortest line</span><span><i class="line candidate"></i>Gentler route</span><span><i class="zone"></i>Separate burden fields</span></div>
        <div class="map-callout" id="map-callout" aria-live="polite">Rust is preparing the sample route…</div>
      </div>
      <aside class="results" aria-live="polite">
        <div class="results-head"><span class="kicker">Decision receipt</span><code id="receipt">pending</code></div>
        <div id="result-body" class="empty-result"><span class="pulse"></span><p>Waiting for the local route core.</p></div>
      </aside>
    </section>
    <section class="how"><div><span class="kicker">What changes</span><h2>One route. Four promises kept separate.</h2></div><p>Shadebound adds a calibrated upper bound to each authored field, then accepts a route only when every ceiling passes. Distance breaks ties; it never erases a breached limit.</p></section>
  </main>
  <footer><span>Shadebound · MIT licensed</span><span>Route rehearsal, not accessibility certification or emergency guidance.</span></footer>
`;

const origin: [number, number] = [-79.3832, 43.6532];
const map = new maplibregl.Map({
  container: 'map',
  style: { version: 8, sources: {}, layers: [{ id: 'paper', type: 'background', paint: { 'background-color': '#e9eadf' } }] },
  center: origin,
  zoom: 17.5,
  bearing: -14,
  pitch: 38,
  attributionControl: false,
  dragRotate: false,
});
map.addControl(new maplibregl.NavigationControl({ showCompass: false }), 'bottom-right');

type DeckPath = { id: string; baseline: boolean; path: [number, number][] };
let deckPaths: DeckPath[] = [];
let h3Polygons: [number, number][][] = [];
let showH3 = true;
let accepted: Analysis | null = null;

const overlay = new MapboxOverlay({ interleaved: false, layers: [] });
map.addControl(overlay as unknown as maplibregl.IControl);

function localToLngLat(x: number, y: number): [number, number] {
  const latitude = origin[1] + y / 111_320;
  const longitude = origin[0] + x / (111_320 * Math.cos(origin[1] * Math.PI / 180));
  return [longitude, latitude];
}

function updateLayers(): void {
  const pathLayer = new PathLayer<DeckPath>({
    id: 'routes', data: deckPaths, getPath: (item) => item.path,
    getColor: (item) => item.baseline ? [86, 91, 87, 170] : [215, 102, 53, 255],
    getWidth: (item) => item.baseline ? 2.5 : 5.5, widthUnits: 'pixels', capRounded: true, jointRounded: true,
    pickable: true,
  });
  const supportLayer = new PolygonLayer<[number, number][]>({
    id: 'h3-support', data: showH3 ? h3Polygons : [], getPolygon: (polygon) => polygon,
    getFillColor: [47, 111, 90, 16], getLineColor: [47, 111, 90, 92], lineWidthMinPixels: 1, stroked: true, filled: true,
  });
  const endpoints = deckPaths.length === 0 ? [] : [localToLngLat(6, 10), localToLngLat(94, 60)];
  const pointsLayer = new ScatterplotLayer<[number, number]>({
    id: 'endpoints', data: endpoints, getPosition: (point) => point, getRadius: 3.2, radiusUnits: 'meters',
    getFillColor: [20, 34, 29, 255], getLineColor: [247, 242, 225, 255], lineWidthMinPixels: 2, stroked: true,
  });
  overlay.setProps({ layers: [supportLayer, pathLayer, pointsLayer] });
}

function requestFromForm(): RequestModel {
  const number = (id: string): number => Number((document.querySelector<HTMLInputElement>(`#${id}`))!.value);
  return {
    visitor_label: document.querySelector<HTMLInputElement>('#visitor-label')!.value,
    limits: { noise: number('noise'), heat: number('heat'), crowd: number('crowd'), max_distance_overhead_pct: number('overhead'), step_free: document.querySelector<HTMLInputElement>('#step-free')!.checked },
    seed: number('seed'), time_window: document.querySelector<HTMLSelectElement>('#time-window')!.value,
  };
}

function renderResult(analysis: Analysis): void {
  const selected = analysis.selected;
  const result = document.querySelector<HTMLDivElement>('#result-body')!;
  if (!selected) {
    result.className = 'abstention';
    result.innerHTML = `<span class="result-symbol">—</span><h3>No supported route</h3><p>${analysis.abstention ?? 'The route core abstained.'}</p><small>Last accepted map and receipt were preserved.</small>`;
    document.querySelector('#map-callout')!.textContent = 'No new route accepted · previous rehearsal preserved';
    return;
  }
  document.querySelector('#receipt')!.textContent = analysis.receipt;
  result.className = 'accepted';
  result.innerHTML = `
    <div class="verdict"><span class="result-symbol">✓</span><div><small>Supported in this sample</small><h3>${selected.label}</h3></div></div>
    <div class="route-stats"><div><strong>${selected.distance_m.toFixed(0)} m</strong><span>route length</span></div><div><strong>+${selected.overhead_pct.toFixed(1)}%</strong><span>vs shortest</span></div></div>
    <div class="ledgers">${selected.ledgers.map((ledger) => `<article><div><span>${ledger.id}</span><b>${ledger.upper.toFixed(1)} / ${ledger.limit.toFixed(0)}</b></div><div class="meter"><i style="width:${Math.min(100, ledger.upper / ledger.limit * 100).toFixed(1)}%"></i></div><small>${ledger.provenance.kind} · +${ledger.conformal_radius} support radius</small></article>`).join('')}</div>
    <details><summary>Evidence and limits</summary><p>${analysis.integrations.worldgraph_nodes} typed WorldGraph nodes · ${analysis.integrations.apf_candidates} seeded APF candidates · ${analysis.integrations.arrow_rows} Arrow rows.</p><ul>${analysis.non_claims.map((claim) => `<li>${claim}</li>`).join('')}</ul></details>`;
  document.querySelector('#map-callout')!.textContent = `Accepted ${selected.route_id} · ${selected.blocked_intersections} blocked-zone crossings`;
}

function acceptAnalysis(analysis: Analysis): void {
  const points = decodeArrow(analysis.arrow_ipc_base64);
  const grouped = groupRoutes(points);
  deckPaths = [...grouped.entries()].map(([id, route]) => ({ id, baseline: route[0]?.baseline ?? false, path: route.map((point) => localToLngLat(point.x, point.y)) }));
  const cells = new Set<string>();
  for (const point of points) {
    const [longitude, latitude] = localToLngLat(point.x, point.y);
    cells.add(latLngToCell(latitude, longitude, 12));
  }
  h3Polygons = [...cells].map((cell) => cellToBoundary(cell).map(([latitude, longitude]) => [longitude, latitude] as [number, number]));
  accepted = analysis;
  updateLayers();
  renderResult(analysis);
  localStorage.setItem('shadebound.accepted.v1', JSON.stringify({ request: analysis.request, receipt: analysis.receipt }));
}

function runPlan(request: RequestModel, storedReceipt?: string): void {
  let envelope: Envelope;
  try { envelope = JSON.parse(analyze(JSON.stringify(request))) as Envelope; }
  catch (error) { showError(`Rust/WASM failed explicitly: ${String(error)}`); return; }
  if (!envelope.ok) { showError(`${envelope.error.code}: ${envelope.error.message}`); return; }
  if (!envelope.data.selected) { renderResult(envelope.data); return; }
  try {
    acceptAnalysis(envelope.data);
    if (storedReceipt !== undefined) {
      document.querySelector('#map-callout')!.textContent = storedReceipt === envelope.data.receipt
        ? `Restored and revalidated receipt ${envelope.data.receipt}`
        : `Stored receipt mismatch; recomputed and revalidated receipt ${envelope.data.receipt}`;
    }
  } catch (error) { showError(`Arrow/H3 presentation contract rejected the route: ${String(error)}`); }
}

function showError(message: string): void {
  const result = document.querySelector<HTMLDivElement>('#result-body')!;
  result.className = 'error-result';
  result.innerHTML = `<span class="result-symbol">!</span><h3>New input rejected</h3><p>${message}</p><small>Last accepted route remains on the map.</small>`;
  document.querySelector('#map-callout')!.textContent = accepted ? `Preserving accepted receipt ${accepted.receipt}` : 'No accepted route yet';
}

function populate(request: RequestModel): void {
  document.querySelector<HTMLInputElement>('#visitor-label')!.value = request.visitor_label;
  document.querySelector<HTMLSelectElement>('#time-window')!.value = request.time_window;
  for (const id of ['noise', 'heat', 'crowd'] as const) {
    document.querySelector<HTMLInputElement>(`#${id}`)!.value = String(request.limits[id]);
    document.querySelector<HTMLOutputElement>(`#${id}-value`)!.value = String(request.limits[id]);
  }
  document.querySelector<HTMLInputElement>('#overhead')!.value = String(request.limits.max_distance_overhead_pct);
  document.querySelector<HTMLInputElement>('#step-free')!.checked = request.limits.step_free;
  document.querySelector<HTMLInputElement>('#seed')!.value = String(request.seed);
}

const defaultRequest: RequestModel = { visitor_label: 'My calm visit', limits: { noise: 58, heat: 55, crowd: 60, max_distance_overhead_pct: 25, step_free: true }, seed: 42, time_window: 'calm' };
document.querySelector<HTMLFormElement>('#controls')!.addEventListener('submit', (event) => { event.preventDefault(); runPlan(requestFromForm()); });
document.querySelector<HTMLButtonElement>('#reset')!.addEventListener('click', () => { populate(defaultRequest); runPlan(defaultRequest); });
for (const id of ['noise', 'heat', 'crowd']) document.querySelector<HTMLInputElement>(`#${id}`)!.addEventListener('input', (event) => {
  document.querySelector<HTMLOutputElement>(`#${id}-value`)!.value = (event.target as HTMLInputElement).value;
});
document.querySelector<HTMLInputElement>('#support-cells')!.addEventListener('change', (event) => { showH3 = (event.target as HTMLInputElement).checked; updateLayers(); });

void initWasm().then(() => {
  const status = document.querySelector('#runtime-status')!; status.innerHTML = '<span></span>Rust/WASM ready'; status.classList.add('ready');
  const saved = localStorage.getItem('shadebound.accepted.v1');
  if (saved) {
    try {
      const parsed = JSON.parse(saved) as { request: RequestModel; receipt: string };
      if (typeof parsed.receipt !== 'string' || parsed.receipt.length === 0) throw new Error('stored receipt is missing');
      populate(parsed.request);
      runPlan(parsed.request, parsed.receipt);
      return;
    }
    catch { localStorage.removeItem('shadebound.accepted.v1'); }
  }
  runPlan(defaultRequest);
}).catch((error: unknown) => { showError(`Rust/WASM could not load. No TypeScript fallback was activated. ${String(error)}`); });

declare global { interface Window { __shadeboundAnalyze?: (raw: string) => string } }
window.__shadeboundAnalyze = (raw: string) => analyze(raw);

void map.once('load', () => {
  map.resize();
  map.fitBounds([localToLngLat(2, 4), localToLngLat(98, 66)], { padding: 44, duration: 0 });
});
