export type Match = { mrId?: string | null; cfId?: number | null; cf: boolean; mr: boolean; source: 'CurseForge' | 'Modrinth' | null };
export type Inventory = { files: Record<string, Match>; failed: string[] };

export function catalogMatch(file?: Match) {
  if (!file) return '';
  if (file.cf && file.mr) return 'Both';
  return file.cf ? 'CurseForge' : file.mr ? 'Modrinth' : 'Unmatched';
}

export type Release = { old: string; name: string; file: number | string; date: string; hash: string };
export type Scan = { active: string[]; unknown: string[]; updates: Release[] };
export const provider = (r: Release) => typeof r.file === 'number' ? 'CurseForge' : 'Modrinth';

export function combineUpdates(scans: Scan[], inventory?: Inventory) {
  const active = Array.from(new Set(scans.flatMap((s) => s.active))).sort();
  const matched = new Set<string>();
  const byFile = new Map<string, Release[]>();
  for (const scan of scans) {
    const missing = new Set(scan.unknown);
    for (const file of scan.active) if (!missing.has(file)) matched.add(file);
    for (const update of scan.updates) {
      if (!Number.isFinite(Date.parse(update.date))) continue;
      const options = byFile.get(update.old) || [];
      options.push(update);
      byFile.set(update.old, options);
    }
  }
  const updates = [];
  const unchanged: string[] = [];
  const unknown: string[] = [];
  for (const old of active) {
    const options = byFile.get(old);
    if (!options) {
      (matched.has(old) ? unchanged : unknown).push(old);
      continue;
    }
    const source = inventory?.files[old]?.source;
    options.sort((a, b) => {
      const delta = a.hash === b.hash ? 0 : Date.parse(b.date) - Date.parse(a.date);
      return delta || Number(provider(b) === source) - Number(provider(a) === source);
    });
    const best = options[0];
    updates.push({ best, mirror: options.find((r) => r !== best && r.hash === best.hash) });
  }
  return { updates, unchanged, unknown };
}

export function modSelection(ids: (number | string)[]) {
  const curseforge = ids.filter((id) => typeof id === 'number');
  const versions = ids.filter((id) => typeof id === 'string');
  if (!versions.length) return { name: 'CurseForge', files: curseforge };
  if (!curseforge.length) return { name: 'Modrinth', files: { versions } };
  return { name: 'combined', files: { curseforge, versions } };
}
