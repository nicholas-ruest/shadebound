import { describe, expect, it } from 'vitest';
import { cellToBoundary, latLngToCell } from 'h3-js';
import { decodeArrow, groupRoutes, type RoutePoint } from '../web/src/contract';

describe('Arrow contract boundary', () => {
  it('rejects corrupt IPC without a semantic fallback', () => {
    expect(() => decodeArrow(btoa('not-arrow-ipc'))).toThrow();
  });

  it('groups and orders Rust-produced route rows', () => {
    const points: RoutePoint[] = [
      { routeId: 'route-a', index: 1, x: 2, y: 2, baseline: false },
      { routeId: 'route-a', index: 0, x: 1, y: 1, baseline: false },
      { routeId: 'baseline', index: 0, x: 0, y: 0, baseline: true },
    ];
    const grouped = groupRoutes(points);
    expect(grouped.get('route-a')?.map((point) => point.index)).toEqual([0, 1]);
    expect(grouped.get('baseline')?.[0]?.baseline).toBe(true);
  });

  it('creates bounded Uber H3 support cells and rejects an invalid resolution', () => {
    const cell = latLngToCell(43.6532, -79.3832, 12);
    expect(cellToBoundary(cell)).toHaveLength(6);
    expect(() => latLngToCell(43.6532, -79.3832, 99)).toThrow();
  });
});
