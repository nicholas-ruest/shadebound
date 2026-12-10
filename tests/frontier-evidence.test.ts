import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

interface CalibrationFixture {
  id: string;
  seed: number;
  predicted: { noise: number; heat: number; crowd: number };
  observed: { noise: number; heat: number; crowd: number };
}

interface HeldOutFixture {
  id: string;
  profile_id: string;
  seed: number;
  time_window: 'calm' | 'typical' | 'busy';
  limits: { noise: number; heat: number; crowd: number; max_distance_overhead_pct: number };
}

async function fixture<T>(name: string): Promise<T> {
  return JSON.parse(await readFile(new URL(`../evidence/${name}`, import.meta.url), 'utf8')) as T;
}

describe('frontier evidence separation', () => {
  it('uses twelve explicit calibration residual fixtures', async () => {
    const calibration = await fixture<CalibrationFixture[]>('calibration-fixtures.json');
    expect(calibration).toHaveLength(12);
    expect(new Set(calibration.map((item) => item.id)).size).toBe(12);
    expect(calibration.every((item) => item.seed >= 0 && item.seed <= 11)).toBe(true);
    expect(calibration.every((item) => ['noise', 'heat', 'crowd'].every((ledger) => Number.isFinite(item.predicted[ledger as keyof CalibrationFixture['predicted']]) && Number.isFinite(item.observed[ledger as keyof CalibrationFixture['observed']])))).toBe(true);
  });

  it('keeps varied held-out profiles disjoint from calibration selection data', async () => {
    const calibration = await fixture<CalibrationFixture[]>('calibration-fixtures.json');
    const heldOut = await fixture<HeldOutFixture[]>('held-out-fixtures.json');
    const calibrationSeeds = new Set(calibration.map((item) => item.seed));
    expect(heldOut).toHaveLength(30);
    expect(new Set(heldOut.map((item) => item.id)).size).toBe(30);
    expect(heldOut.every((item) => !calibrationSeeds.has(item.seed))).toBe(true);
    expect(new Set(heldOut.map((item) => item.profile_id)).size).toBeGreaterThanOrEqual(6);
    expect(new Set(heldOut.map((item) => item.time_window))).toEqual(new Set(['calm', 'typical', 'busy']));
    expect(new Set(heldOut.map((item) => JSON.stringify(item.limits))).size).toBeGreaterThanOrEqual(6);
  });

  it('records derived calibration and overlap evidence in the committed result', async () => {
    const result = await fixture<Record<string, unknown>>('frontier-result.json');
    expect(result.calibration_radii_derived_from_fixtures).toBe(true);
    expect(result.selection_evaluation_seed_overlap_count).toBe(0);
    expect(result.held_out_unique_profiles).toBeGreaterThanOrEqual(6);
    expect(result.held_out_time_windows).toBe(3);
  });
});
