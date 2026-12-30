import { expect, test } from 'bun:test';
import { catalogMatch, combineUpdates, modSelection } from '../frontend/src/sources';

test('cross-catalog lookup works both ways without guessing a download source', () => {
  const files = {
    a: { cf: true, mr: false, source: null },
    b: { cf: false, mr: true, source: null },
    c: { cf: true, mr: true, source: null },
    d: { cf: false, mr: false, source: null },
  };
  expect(Object.values(files).map(catalogMatch)).toEqual(['CurseForge', 'Modrinth', 'Both', 'Unmatched']);
  expect(catalogMatch()).toBe('');
});
test('latest stable files are merged by installed JAR, including single-catalog matches and mirrors', () => {
  const a = { old: 'a.jar', name: 'a2.jar', hash: 'x', date: '2026-01-01T23:30:00Z', file: 999 };
  const b = { ...a, name: 'a3.jar', hash: 'y', date: '2026-01-02T02:00:00+01:00', file: 'mr' };
  const active = ['a.jar', 'b.jar', 'c.jar', 'd.jar', 'e.jar'];
  const cf = { active, unknown: ['c.jar', 'e.jar'], updates: [a, { ...a, old: 'b.jar' }] };
  const mr = { active, unknown: ['b.jar', 'e.jar'], updates: [b, { ...b, old: 'c.jar' }] };
  const result = combineUpdates([cf, mr]);
  expect(result.updates.map((r) => r.best.file)).toEqual(['mr', 999, 'mr']);
  expect(result.unknown).toEqual(['e.jar']);
  expect(result.unchanged).toEqual(['d.jar']);
  expect(combineUpdates([cf]).updates.length).toBe(2);
  expect(combineUpdates([mr, cf]).updates[0].best).toEqual(b);
  const mirror = { ...mr, updates: [{ ...b, hash: 'x' }] };
  expect(combineUpdates([cf, mirror]).updates[0].mirror?.file).toBe('mr');
  const inventory = { files: { 'a.jar': { cf: true, mr: true, source: 'Modrinth' as const } }, failed: [] };
  expect(combineUpdates([cf, mirror], inventory).updates[0].best.file).toBe('mr');
});

test('one request carries both providers without changing single-source formats', () => {
  expect(modSelection([1, '2', 3]).files).toEqual({ curseforge: [1, 3], versions: ['2'] });
  expect(modSelection(['mr', 8]).name).toBe('combined');
  expect(modSelection([1]).files).toEqual([1]);
  expect(modSelection(['2']).files).toEqual({ versions: ['2'] });
});
