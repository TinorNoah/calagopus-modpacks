import { axiosInstance } from '@/api/axios.ts';
import { safeLocalStorageGet, safeLocalStorageSet } from '@/lib/safeStorage.ts';
export type Pack = {
  id: number;
  name: string;
  slug: string;
  author: string;
  logo?: string;
  updated: string;
  summary: string;
  downloads: number;
  genres: string[];
  tags: string[] | null;
  images: { preview: string; url: string }[];
};
export type Release = { id: number; server: number; version: string; tags: string[]; channel: number; date: string };
export type Detail = { pack: Pack; versions: Release[]; manifests: Omit<Release, 'server'>[]; more: boolean };
export type Receipt = {
  modBackup?: string;
  modConfigHash?: string;
  manifest?: boolean;
  skipped?: number;
  count?: number;
  clientExcluded?: number;
  required?: string;
  modrinth?: { project: string; version: string; published: string };
  name: string;
  version: string;
  project: number | 'mrpack' | 'standalone';
  file: number | string;
  server?: number;
  tags: string[];
  backup?: string;
};
export type Controls = {
  curseforge: boolean;
  modrinth: boolean;
  imports: boolean;
  addons: boolean;
  adminOnly: boolean;
};
export type Status = {
  projectLinks: import('./ProjectLinks').ProjectLink[];
  controls: Controls;
  daily: boolean;
  dailyTime: string | null;
  recovery: boolean;
  job: { running: boolean; failed: boolean; message: string };
  installed: Receipt | null;
  folders: string[];
};
export type Review =
  | {
      pack: Pack;
      release: Omit<Release, 'server'>;
      manifest?: {
        digest: string;
        bytes: number;
        count: number;
        overrides: number;
        skipped: number;
        loaders: string[];
      };
    }
  | { action: 'restore' | 'trash'; backup: string; scope?: 'mods' | 'mods_config'; snapshot?: Receipt | null }
  | { action: 'recover' };
export const loaders = ['Forge', 'Fabric', 'Quilt', 'NeoForge'];
export const gameVersion = (tags?: string[] | null) => tags?.find((t) => /^\d+\.\d+/.test(t));
export const loader = (tags?: string[] | null) => tags?.find((t) => loaders.includes(t));
export const title = (p: Pack) => p.name.split(/\s+[-|–]\s+|\s+\[/)[0] || p.name;
export const channel = (c: number) => ['', 'Release', 'Beta', 'Alpha'][c] || 'Other';
export const fmt = new Intl.NumberFormat('en', { notation: 'compact', maximumFractionDigits: 1 });
export const date = (s: string) =>
  s ? new Date(s).toLocaleDateString('en', { day: 'numeric', month: 'short', year: 'numeric' }) : 'Unknown';
export const size = (n: number) =>
  n < 1048576
    ? Math.ceil(n / 1024) + ' KiB'
    : n >= 1073741824
      ? (n / 1073741824).toFixed(2) + ' GiB'
      : (n / 1048576).toFixed(1) + ' MiB';
export const project = (p: Pack) => 'https://www.curseforge.com/minecraft/modpacks/' + encodeURIComponent(p.slug);
export const categories: Record<string, string> = {
  '4475': 'Adventure & RPG',
  '4476': 'Exploration',
  '4473': 'Magic',
  '4472': 'Tech',
  '4478': 'Quests',
  '4484': 'Multiplayer',
  '4479': 'Hardcore',
  '4736': 'Skyblock',
  '5128': 'Vanilla+',
  '4481': 'Lightweight',
  '7418': 'Horror',
  '4482': 'Extra large',
  '4483': 'Combat',
};
export const sortBy: Record<string, string> = {
  '2': 'Popular',
  '3': 'Recently updated',
  '6': 'Most downloaded',
  '11': 'New releases',
  '4': 'Name A–Z',
};
export const key = 'brainafk.modpacks.saved.v2';
export function savedPacks(): number[] {
  try {
    const rows = JSON.parse(safeLocalStorageGet(key) || '[]');
    if (!Array.isArray(rows)) return [];
    const ids = [
      ...new Set<number>(
        rows
          .map((p) => (typeof p === 'number' ? p : p?.id))
          .filter((id) => Number.isInteger(id) && id > 0 && id <= 4294967295),
      ),
    ];
    if (rows.some((p) => typeof p !== 'number')) safeLocalStorageSet(key, JSON.stringify(ids));
    return ids;
  } catch {
    return [];
  }
}
export async function get<T>(url: string, params?: object, signal?: AbortSignal) {
  return (await axiosInstance.get<T>(url, { params, signal })).data;
}
export function releases(url: string, project: number, page = 0) {
  return {
    queryKey: [url, 'releases', project, page],
    queryFn: ({ signal }: { signal: AbortSignal }) => get<Detail>(url + '/catalog', { project, page }, signal),
    enabled: !!project,
    retry: false,
    staleTime: 60000,
  };
}
export function suggested(data: Detail | undefined, installed: Receipt | null) {
  if (!installed || !data || data.pack.id !== installed.project || !Array.isArray(installed.tags)) return;
  const game = gameVersion(installed.tags),
    type = loader(installed.tags);
  if (!game || !type) return;
  return data.versions.find(
    (v) => v.id > Number(installed.file) && v.channel === 1 && v.tags.includes(game) && v.tags.includes(type),
  );
}

export function playerRelease(receipt: Receipt, pack?: Pack) {
  if (receipt.project === 'mrpack') {
    const source = receipt.modrinth;
    if (
      source &&
      [source.project, source.version].every((id) => typeof id === 'string' && /^[A-Za-z0-9]{1,32}$/.test(id))
    )
      return 'https://modrinth.com/modpack/' + source.project + '/version/' + source.version;
  } else if (
    pack &&
    receipt.project === pack.id &&
    /^[a-z0-9_-]+$/i.test(pack.slug) &&
    typeof receipt.file === 'number' &&
    Number.isSafeInteger(receipt.file) &&
    receipt.file > 0
  ) {
    return project(pack) + '/files/' + receipt.file;
  }
}
export function runtimeMismatch(egg: string, previous: Receipt | null, tags: string[], required?: string) {
  const hint = egg.toLowerCase();
  const known = ['NeoForge', 'Fabric', 'Quilt', 'Forge'].find(
    (k) => hint.includes(k.toLowerCase()) && !hint.includes('curseforge'),
  );
  const target = loader(tags);
  if (target && known && target !== known) return true;
  if (!previous || !Array.isArray(previous.tags)) return false;
  return (
    [loader(previous.tags), gameVersion(previous.tags)].some((t) => t && !tags.includes(t)) ||
    !!(required && previous.required && previous.required !== required)
  );
}
