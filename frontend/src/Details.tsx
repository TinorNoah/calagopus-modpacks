import {
  Alert,
  MultiSelect,
  Button,
  Checkbox,
  Drawer,
  Group,
  Loader,
  Modal,
  Select,
  Stack,
  Text,
  TextInput,
} from '@mantine/core';
import {
  IconChevronLeft,
  IconChevronRight,
  IconExternalLink,
  IconCircleCheck,
  IconDownload,
  IconSearch,
} from '@tabler/icons-react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { axiosInstance, httpErrorToHuman } from '@/api/axios.ts';
import loadDirectory from '@/api/server/files/loadDirectory.ts';
import { useServerStore } from '@/stores/server.ts';
import { Art, Fail, Tags, Save } from './Catalog';
import {
  channel,
  date,
  fmt,
  get,
  gameVersion,
  project,
  releases,
  runtimeMismatch,
  size,
  type Pack,
  type Receipt,
  type Review,
  type Status,
} from './data';

type Props = {
  url: string;
  pack: Pack;
  saved: boolean;
  toggle: (p: Pack) => void;
  close: () => void;
  review: (r: Review) => void;
  installed: Receipt | null;
  busy: boolean;
};
type Finding = {
  project: number;
  file?: number;
  name?: string;
  filename?: string;
  slug?: string;
  reason: string;
  source?: string;
};
type ManifestReport = NonNullable<Extract<Review, { release: unknown }>['manifest']> & {
  blocked: string | null;
  receipt: { tags: string[] };
  game: string;
  loaders: string[];
  required: number;
  total: number;
  issues: Finding[];
  exclusions: Finding[];
};
function findingText(f: Finding) {
  return [
    f.name,
    f.reason,
    f.source && 'From ' + f.source,
    f.filename,
    'Project ' + f.project,
    f.file && 'File ' + f.file,
  ]
    .filter(Boolean)
    .join(' · ');
}

function Findings({ label, items }: { label: string; items: Finding[] }) {
  if (!items.length) return null;
  return (
    <details>
      <summary style={{ cursor: 'pointer', marginTop: 10 }}>
        {label} ({items.length})
      </summary>
      <div style={{ maxHeight: 240, overflow: 'auto', overflowWrap: 'anywhere' }}>
        {items.map((f, i) => {
          const title = f.name || 'Project ' + f.project;
          const link =
            f.slug && /^[a-z0-9_-]+$/i.test(f.slug)
              ? 'https://www.curseforge.com/minecraft/mc-mods/' + f.slug + (f.file ? '/files/' + f.file : '')
              : null;
          return (
            <div key={i} style={{ paddingBlock: 8, borderBottom: '1px solid var(--mantine-color-default-border)' }}>
              {link ? (
                <a href={link} target='_blank' rel='noreferrer' className='cf-link'>
                  {title} <IconExternalLink size={13} />
                </a>
              ) : (
                <strong>{title}</strong>
              )}
              <Text size='sm'>
                {f.reason}
                {f.source && ' · From ' + f.source}
              </Text>
              <Text size='xs' c='dimmed'>
                Project {f.project}
                {f.file && ' · File ' + f.file}
                {f.filename && ' · ' + f.filename}
              </Text>
            </div>
          );
        })}
      </div>
    </details>
  );
}
function downloadReport(name: string, version: string, report: ManifestReport) {
  const text = [
    name,
    version,
    'Minecraft ' + report.game + ' · ' + report.loaders.join(', '),
    report.blocked || 'No blocking issues found during inspection.',
    report.count + ' candidate JARs',
    '',
    'Blocking issues',
    ...report.issues.map(findingText),
    '',
    'Excluded entries',
    ...report.exclusions.map(findingText),
  ].join('\n');
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([text], { type: 'text/plain;charset=utf-8' }));
  a.download = 'modpack-compatibility.txt';
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

function ManifestCheck({
  url,
  pack,
  review,
  busy,
  files,
}: {
  url: string;
  pack: Pack;
  review: Props['review'];
  busy: boolean;
  files: import('./data').Detail['manifests'];
}) {
  const [selected, choose] = useState<string | null>(null);
  const current = files.find((f) => String(f.id) === selected) ?? files[0];
  const check = useMutation({
    mutationFn: (file: number) => get<ManifestReport>(url + '/catalog', { project: pack.id, file, manifest: true }),
    retry: false,
    gcTime: 0,
  });
  if (!current) return null;
  const result = check.variables === current.id ? check.data : undefined;
  return (
    <Stack gap='xs'>
      <h3>Releases without a server ZIP</h3>
      <Text size='sm' c='dimmed'>
        Inspect a pack ZIP up to 32 MiB before installing. The panel checks download availability. Server compatibility
        still depends on the mods and loader.
      </Text>
      <Select
        searchable
        label='Pack release'
        allowDeselect={false}
        disabled={check.isPending}
        value={String(current.id)}
        onChange={(id) => {
          choose(id);
          check.reset();
        }}
        data={files.map((f) => ({ value: String(f.id), label: f.version }))}
      />
      <Button variant='light' loading={check.isPending} onClick={() => check.mutate(current.id)}>
        Inspect manifest
      </Button>
      {check.error && check.variables === current.id && <Alert color='red'>{httpErrorToHuman(check.error)}</Alert>}
      {result && (
        <Alert
          color={result.blocked ? 'orange' : 'blue'}
          title={'Minecraft ' + result.game + ' · ' + result.loaders.join(', ')}
        >
          <Text size='sm'>
            {result.required} required · {result.total - result.required} optional · {result.issues.length} blocking
            issues
          </Text>
          <Text size='sm'>
            {result.count} candidate JARs · {result.overrides} overrides · {size(result.bytes)} before client filtering
          </Text>
          {result.blocked ? (
            <Text size='sm' fw={600}>
              {result.blocked}
            </Text>
          ) : (
            <Button
              mt='xs'
              disabled={busy || check.isPending}
              onClick={() => review({ pack, release: { ...current, tags: result.receipt.tags }, manifest: result })}
            >
              Review manifest install
            </Button>
          )}
          <Findings label='Blocking issues' items={result.issues} />
          <Findings label='Excluded files' items={result.exclusions} />
          <Button
            mt='sm'
            size='xs'
            variant='default'
            leftSection={<IconDownload size={15} />}
            onClick={() => downloadReport(pack.name, current.version, result)}
          >
            Download report
          </Button>
        </Alert>
      )}
    </Stack>
  );
}

export function Details({ url, pack, saved, toggle, close, review, installed, busy }: Props) {
  const [page, go] = useState(0),
    [photo, view] = useState(0),
    [game, setGame] = useState<string | null>(null),
    [stable, filter] = useState(false),
    [term, search] = useState('');
  const files = useQuery(releases(url, pack.id, page));
  const p = files.data?.pack || pack;
  const versions = files.data?.versions || [];
  const manifests = files.data?.manifests || [];
  const games = Array.from(
    new Set([...versions, ...manifests].map((v) => gameVersion(v.tags)).filter((v): v is string => !!v)),
  );
  const matches = (v: (typeof manifests)[number]) =>
    (!stable || v.channel === 1) &&
    (!game || v.tags.includes(game)) &&
    [v.version, ...v.tags].join(' ').toLowerCase().includes(term.trim().toLowerCase());
  const visible = versions.filter(matches);
  const image = p.images[photo] || p.images[0];
  return (
    <Drawer opened onClose={close} position='right' size={690} title='CurseForge · Pack details' padding='lg'>
      <div className='cf cf-detail'>
        {image && (
          <div className='cf-gallery'>
            <Art cls='cf-wide' src={image.url} alt={p.name + ' screenshot ' + (photo + 1)} />
            {p.images.length > 1 && (
              <div className='cf-image-actions'>
                <button
                  className='cf-icon'
                  aria-label='Previous screenshot'
                  onClick={() => view((photo + p.images.length - 1) % p.images.length)}
                >
                  <IconChevronLeft />
                </button>
                {photo + 1} / {p.images.length}
                <button
                  className='cf-icon'
                  aria-label='Next screenshot'
                  onClick={() => view((photo + 1) % p.images.length)}
                >
                  <IconChevronRight />
                </button>
              </div>
            )}
          </div>
        )}
        <div className='cf-line'>
          <Art cls='cf-big' src={p.logo} />
          <div className='cf-grow'>
            <h2>{p.name}</h2>
            <small>
              {p.author} · {fmt.format(p.downloads)} downloads
            </small>
          </div>
          <Save pack={p} saved={saved} toggle={toggle} />
        </div>
        <Text size='sm'>{p.summary}</Text>
        <div className='cf-tools cf-wrap'>
          <span className='cf-tags'>
            {p.genres.slice(0, 5).map((g) => (
              <span key={g}>{g}</span>
            ))}
          </span>
          <a className='cf-link' href={project(p)} target='_blank' rel='noreferrer'>
            CurseForge <IconExternalLink size={15} />
          </a>
        </div>
        <div className='cf-line'>
          <h3>Server releases</h3>
          <Checkbox ml='auto' label='Stable only' checked={stable} onChange={(e) => filter(e.currentTarget.checked)} />
        </div>
        <Group gap='xs' wrap='nowrap'>
          <TextInput
            style={{ flex: 1 }}
            aria-label='Search releases'
            leftSection={<IconSearch size={15} />}
            placeholder='Version or loader'
            value={term}
            onChange={(e) => search(e.currentTarget.value)}
          />
          <Select
            w='42%'
            aria-label='Minecraft version'
            placeholder='All versions'
            data={games}
            clearable
            value={game}
            onChange={setGame}
          />
        </Group>
        {files.isPending ? (
          <Loader />
        ) : files.error ? (
          <Fail error={files.error} retry={files.refetch} />
        ) : !visible.length ? (
          <Alert color='gray'>
            {versions.length
              ? 'No matches on this page. Clear the filters or try an older page.'
              : 'No linked server ZIPs on this page.'}
          </Alert>
        ) : (
          <div>
            {visible.map((v) => {
              const active = installed?.file === v.id && installed.project === p.id;
              return (
                <div key={v.id} className='cf-row'>
                  <div className='cf-grow'>
                    <strong>{v.version}</strong>
                    <small>
                      {date(v.date)} · {channel(v.channel)} · {v.tags.join(' / ')}
                    </small>
                    <a className='cf-link' target='_blank' rel='noreferrer' href={project(p) + '/files/' + v.id}>
                      Release notes <IconExternalLink size={13} />
                    </a>
                  </div>
                  {active ? (
                    <span className='cf-ok'>
                      <IconCircleCheck size={16} />
                      Installed
                    </span>
                  ) : (
                    <Button variant='light' size='xs' disabled={busy} onClick={() => review({ pack: p, release: v })}>
                      {installed?.project === p.id ? (v.id > Number(installed.file) ? 'Update' : 'Switch') : 'Install'}
                    </Button>
                  )}
                </div>
              );
            })}
          </div>
        )}
        <ManifestCheck key={page} url={url} pack={p} review={review} busy={busy} files={manifests.filter(matches)} />
        {(page > 0 || files.data?.more) && (
          <Group justify='center'>
            <Button
              disabled={!page}
              variant='default'
              onClick={() => {
                go(page - 1);
                setGame(null);
              }}
            >
              Newer
            </Button>
            {page + 1}
            <Button
              disabled={!files.data?.more}
              variant='default'
              onClick={() => {
                go(page + 1);
                setGame(null);
              }}
            >
              Older
            </Button>
          </Group>
        )}
      </div>
    </Drawer>
  );
}

export function Confirm({
  url,
  item,
  status,
  close,
  done,
}: {
  url: string;
  item: Review;
  status: Status;
  close: () => void;
  done: () => void;
}) {
  const [verify, setVerify] = useState(false);
  const [checked, confirm] = useState(false);
  const install = 'release' in item ? item : null;
  const manifest = install?.manifest;
  const action = 'action' in item ? item.action : 'install';
  const trash = action === 'trash',
    recover = action === 'recover';
  const file = install?.release.id,
    id = install?.pack.id;
  const preview = useQuery({
    queryKey: [url, 'preview', id, file, manifest?.digest],
    enabled: !!install,
    retry: false,
    queryFn: async () =>
      manifest
        ? { bytes: manifest.bytes, filename: manifest.count + ' candidate mods · ' + manifest.overrides + ' overrides' }
        : get<{ bytes: number; filename: string }>(url + '/catalog', { project: id, file }),
  });
  const power = useServerStore((s) => s.state),
    egg = useServerStore((s) => s.server.egg.name),
    quota = useServerStore((s) => s.server.limits.disk),
    disk = useServerStore((s) => s.stats?.diskBytes);
  const space = quota > 0 && disk != null ? Math.max(0, quota * 1048576 - disk) : null;
  const tooBig = space != null && preview.data && preview.data.bytes > space;
  const previous = status.installed;
  const mismatch = install && runtimeMismatch(egg, previous, install.release.tags);
  const [preserve, retain] = useState<string[]>([]);
  const uuid = useServerStore((s) => s.server.uuid);
  const same = !!install && previous?.project === id;
  const configs = useQuery({
    queryKey: ['cf-config', uuid, previous?.file],
    enabled: same,
    retry: false,
    queryFn: async () => {
      const result = await loadDirectory(uuid, '/config', 1, 'name_asc');
      return result.entries.data
        .filter(
          (e) =>
            e.file &&
            !e.symlink &&
            e.size <= 1048576 &&
            !e.name.startsWith('.') &&
            /\.(json5?|toml|cfg|ya?ml|properties)$/.test(e.name),
        )
        .map((e) => e.name);
    },
  });
  const mutation = useMutation({
    mutationFn: () =>
      axiosInstance.post(
        url,
        'backup' in item
          ? { action, backup: item.backup, scope: item.scope, file: trash ? undefined : item.snapshot?.file }
          : recover
            ? { action }
            : { action: 'install', project: id, file, verify, preserve, manifest: manifest?.digest },
      ),
    onSuccess: done,
  });
  return (
    <Modal
      title={
        install
          ? 'Review CurseForge installation'
          : trash
            ? 'Move backup to Trash?'
            : recover
              ? 'Recover interrupted change'
              : 'Restore pack folders'
      }
      opened
      centered
      size='lg'
      onClose={() => !mutation.isPending && close()}
    >
      <Stack className='cf'>
        {install ? (
          <>
            <div className='cf-line'>
              <Art cls='cf-big' src={install.pack.logo} />
              <div>
                <strong>{install.release.version}</strong>
                <Tags tags={install.release.tags} />
              </div>
            </div>
            {preview.isPending ? (
              <Loader size='sm' />
            ) : preview.error ? (
              <Fail error={preview.error} retry={preview.refetch} />
            ) : (
              <div className='cf-row'>
                <IconDownload />
                <div className='cf-grow'>
                  <strong>{preview.data.filename}</strong>
                  <small>
                    {size(preview.data.bytes)} download{' '}
                    {space != null && ' · ' + size(space) + ' free before extraction'}
                  </small>
                </div>
              </div>
            )}
            {manifest && (
              <Alert color='orange' title={'Manifest install · ' + manifest.loaders.join(', ')}>
                No publisher server ZIP. {manifest.skipped} entries excluded during inspection. Additional client-only
                JARs may be removed during staging. Some client mods may remain. Confirm the loader version and take a
                world backup.
              </Alert>
            )}
            {tooBig && <Alert color='red'>There isn’t enough disk space for this pack.</Alert>}
            {mismatch && (
              <Alert color='orange'>
                The loader or game version differs from the server egg or installed pack. This install does not change
                the loader. Verify the runtime before continuing.
              </Alert>
            )}
          </>
        ) : recover ? (
          <Text>
            Reverse the interrupted folder moves. Leave the server offline if any folder has changed unexpectedly.
            Review leftover staging files before starting.
          </Text>
        ) : (
          'backup' in item && (
            <>
              <Text fw={600}>
                {item.scope
                  ? item.scope === 'mods_config'
                    ? 'Mods and settings backup'
                    : 'Mods backup'
                  : item.snapshot?.version || 'Pack folder snapshot'}
              </Text>
              <Text size='xs' style={{ overflowWrap: 'anywhere' }}>
                {item.scope === 'mods_config'
                  ? '.cf-mod-config-backup-'
                  : item.scope === 'mods'
                    ? '.cf-mod-backup-'
                    : '.cf-backup-'}
                {item.backup}
              </Text>
              <Text>
                {trash
                  ? 'This snapshot will leave the backup list. Trash retention follows the server settings.'
                  : 'Move the current pack aside and activate the saved folders. This consumes the snapshot and leaves world data unchanged.'}
              </Text>
            </>
          )
        )}
        {previous && <Text size='sm'>Current pack: {previous.version}</Text>}
        {power !== 'offline' && <Alert color='orange'>Stop the server in Console before continuing.</Alert>}
        {!trash && (
          <>
            {' '}
            <Text size='sm'>
              Pause scheduled starts and back up the world. This will replace the following folders, including local
              edits. Missing folders move out of active use.
            </Text>
            <span className='cf-tags'>
              {status.folders.map((f) => (
                <span key={f}>{f}</span>
              ))}
            </span>
            <Text size='sm'>
              Previous files remain on this disk. Allow room for extraction and backups. The loader, startup command,
              server.properties and standard world folders stay in place.
            </Text>
          </>
        )}
        {same && configs.error && (
          <Alert color='orange'>Could not load config files. Continuing will replace config.</Alert>
        )}
        {same && !!configs.data?.length && (
          <MultiSelect
            searchable
            clearable
            maxValues={16}
            label='Keep local config files'
            description='Optional. Eligible files on the first page of /config. If a selected file is missing in the new release, installation stops.'
            placeholder='Use new defaults'
            value={preserve}
            onChange={retain}
            data={configs.data}
          />
        )}
        {install && !mismatch && (
          <Checkbox
            label='Start and verify after installation'
            checked={verify}
            onChange={(e) => setVerify(e.currentTarget.checked)}
            description='Uses the current Java and loader. Leaves Minecraft running on success. If it starts and then stays offline before verification, the previous folders are restored. A timeout leaves files in place. World changes are not reversed.'
          />
        )}
        <Checkbox
          checked={checked}
          onChange={(e) => confirm(e.currentTarget.checked)}
          label={
            trash
              ? 'I no longer need this backup.'
              : recover
                ? 'I stopped scheduled starts and file edits.'
                : 'I trust this pack and checked compatibility, disk space and backups.'
          }
        />
        {mutation.error && <Alert color='red'>{httpErrorToHuman(mutation.error)}</Alert>}
        <Group justify='flex-end'>
          <Button variant='default' disabled={mutation.isPending} onClick={close}>
            Cancel
          </Button>
          <Button
            loading={mutation.isPending}
            disabled={
              !checked || power !== 'offline' || status.job.running || !!tooBig || (!!install && !preview.isSuccess)
            }
            onClick={() => mutation.mutate()}
          >
            {manifest
              ? 'Install from manifest'
              : install
                ? 'Install server pack'
                : trash
                  ? 'Move to Trash'
                  : recover
                    ? 'Recover files'
                    : 'Restore folders'}
          </Button>
        </Group>
      </Stack>
    </Modal>
  );
}
