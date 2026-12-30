import { Modal, CopyButton, Button, Group, Loader, Select, TextInput, Alert } from '@mantine/core';
import {
  IconArrowUpRight,
  IconArchive,
  IconFolder,
  IconSearch,
  IconRefresh,
  IconPackage,
  IconHistory,
  IconChevronRight,
} from '@tabler/icons-react';
import { IconSettings } from '@tabler/icons-react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Link } from 'react-router';
import { axiosInstance, httpErrorToHuman } from '@/api/axios.ts';
import loadDirectory from '@/api/server/files/loadDirectory.ts';
import getActivity from '@/api/server/getServerActivity.ts';
import { useServerStore } from '@/stores/server.ts';
import type { Section } from './index';
import { Art, Fail, Tags } from './Catalog';
import {
  date,
  get,
  size,
  playerRelease,
  gameVersion,
  loader,
  type Detail,
  type Receipt,
  type Review,
  type Pack,
  suggested,
} from './data';
import { ImportPack } from './ImportPack';
import { ModUpdates, UndoMods } from './ModChanges';
import { ModrinthUpdates } from './Modrinth';
import { catalogMatch, type Inventory } from './sources';
import { ProjectLinks, type ProjectLink } from './ProjectLinks';
import { Runtime } from './Runtime';

async function list(uuid: string, dir: string) {
  const first = await loadDirectory(uuid, dir, 1, 'name_asc');
  const entries = first.entries.data;
  for (let i = 2; entries.length < first.entries.total && i <= 10; i++) {
    const next = await loadDirectory(uuid, dir, i, 'name_asc');
    if (!next.entries.data.length) break;
    entries.push(...next.entries.data);
  }
  return { entries, more: entries.length < first.entries.total };
}

function useRootFolders(uuid: string, enabled: boolean) {
  return useQuery({ queryKey: ['cf-root', uuid], queryFn: () => list(uuid, '/'), retry: false, enabled });
}

export function ArchiveImport({
  installed,
  managed,
  done,
}: {
  installed: Receipt | null;
  managed: string[];
  done: () => void;
}) {
  const uuid = useServerStore((s) => s.server.uuid);
  const folders = useRootFolders(uuid, true);
  const archives =
    folders.data?.entries.filter((e) => e.file && !e.symlink && e.name.endsWith('.mrpack')).map((e) => e.name) || [];
  return <ImportPack installed={installed} folders={managed} done={done} archives={archives} />;
}

export function Library({
  projectLinks,
  controls,
  managed,
  done,
  installed,
  info,
  open,
  review,
  busy,
  section,
  select,
  backupTab,
  chooseBackup,
  refresh,
  loading,
}: {
  projectLinks: ProjectLink[];
  controls: import('./data').Controls;
  managed: string[];
  done: () => void;
  installed: Receipt | null;
  info?: Detail;
  open: (p: Pack) => void;
  review: (v: Review) => void;
  busy: boolean;
  section: Section;
  backupTab: string;
  chooseBackup: (label: string) => void;
  select: (section: Section) => void;
  refresh: () => void;
  loading: boolean;
}) {
  const server = useServerStore((s) => s.server);
  const uuid = server.uuid;
  const offline = useServerStore((s) => s.state) === 'offline';
  const [mod, chooseMod] = useState('');
  const toggle = useMutation({
    mutationFn: () =>
      axiosInstance.post('/api/client/servers/' + uuid + '/extensions/in.brainafk.modpacks', {
        action: 'toggle',
        name: mod,
      }),
    onSuccess: done,
  });
  const root = '/server/' + server.uuidShort;
  const base = '/api/client/servers/' + uuid + '/extensions/in.brainafk.modpacks';
  const [term, setTerm] = useState(''),
    [sort, order] = useState<string | null>('Name'),
    [limit, show] = useState(20);
  const folders = useRootFolders(uuid, !busy);
  const [selected, inspect] = useState('');
  const snapshot = useQuery({
    queryKey: ['snapshot', uuid, selected],
    queryFn: () =>
      get<{ installed: Receipt | null; folders: string[]; added: string[]; removed: string[] }>(
        '/api/client/servers/' + uuid + '/extensions/in.brainafk.modpacks/snapshot',
        { backup: selected },
      ),
    enabled: !!selected && section === 'Backups' && backupTab === 'Pack backups' && !busy,
    retry: false,
  });
  const backups = folders.data?.entries
    .filter((e) => e.directory && !e.symlink && /^\.cf-backup-[0-9a-f-]{36}$/.test(e.name))
    .sort((a, b) => b.modified.getTime() - a.modified.getTime());
  const modBackups = folders.data?.entries
    .filter((e) => e.directory && !e.symlink && /^\.cf-mod-(config-)?backup-[0-9a-f-]{36}$/.test(e.name))
    .sort((a, b) => b.modified.getTime() - a.modified.getTime());
  const hasMods = folders.data?.entries.some((e) => e.directory && e.name === 'mods');
  const mods = useQuery({
    queryKey: ['cf-mods', uuid],
    queryFn: () => list(uuid, '/mods'),
    retry: false,
    enabled: !busy && !!hasMods && (section === 'Mods' || section === 'Overview'),
  });
  const history = useQuery({
    queryKey: ['cf-log', uuid],
    queryFn: () => getActivity(uuid, null, 1, 'server:modpacks.change', 30),
    enabled: section === 'History',
    retry: false,
  });
  const jars = mods.data?.entries.filter((e) => e.file && /\.jar(\.disabled)?$/i.test(e.name)) || [];
  const [filter, setFilter] = useState('All sources');
  const enabled = controls.addons && (controls.curseforge || controls.modrinth);
  const sources = useQuery({
    queryKey: ['cf-sources', uuid, controls.curseforge, controls.modrinth, jars.map((f) => [f.name, f.size, f.modified])],
    queryFn: async () => (await axiosInstance.post<Inventory>(base + '/mods', { sources: true })).data,
    enabled: enabled && !busy && !!jars.length && !mods.isFetching && (section === 'Mods' || section === 'Overview'),
    retry: false,
    staleTime: 60000,
    refetchOnWindowFocus: false,
  });
  const inventory = enabled ? sources.data : undefined;
  const incomplete = !!inventory?.failed.length;
  const label = (filename: string) => {
    const file = inventory?.files[filename];
    if (!file) return null;
    const match = catalogMatch(file);
    return (
      <span className='cf-origin'>
        {file.source && <span>Installed from {file.source}</span>}
        {file.cf && <span data-match='cf'>CurseForge</span>}
        {file.mr && <span data-match='mr'>Modrinth</span>}
        {match === 'Unmatched' && <span>{incomplete ? 'Incomplete scan' : 'Unmatched'}</span>}
      </span>
    );
  };
  const warning = sources.error ? httpErrorToHuman(sources.error) :
    incomplete ? inventory?.failed.join(' and ') + ' lookup failed. Matches may be incomplete.' : '';
  const sourceStatus = enabled && jars.length > 0 && (
    <div className='cf-line cf-wrap cf-match-status' role='status'>
      {sources.isFetching || (!inventory && !warning) ? 'Checking catalog matches…' : warning ||
        jars.filter((f) => inventory?.files[f.name]?.cf || inventory?.files[f.name]?.mr).length + ' of ' + jars.length + ' JARs matched'}
      {(warning || section === 'Mods') && (
        <Button size='compact-xs' variant='subtle' disabled={sources.isFetching} onClick={() => sources.refetch()}>
          {warning ? 'Retry' : 'Rescan sources'}
        </Button>
      )}
    </div>
  );
  const filtered = jars
    .filter((e) => {
      if (!enabled || section !== 'Mods' || !inventory || filter === 'All sources') return true;
      const f = inventory.files[e.name];
      return filter === 'CurseForge' ? f?.cf : filter === 'Modrinth' ? f?.mr : catalogMatch(f) === filter;
    })
    .filter((e) => e.name.toLowerCase().includes(term.toLowerCase()))
    .sort((a, b) =>
      sort === 'Size'
        ? b.size - a.size
        : sort === 'Modified'
          ? b.modified.getTime() - a.modified.getTime()
          : a.name.localeCompare(b.name),
    );
  const update = suggested(info, installed);
  const pack = info?.pack;
  const addons = enabled && installed;
  const modActions = addons && (
    <>
      <ModUpdates inventory={inventory} base={base} offline={offline} done={done} />
    </>
  );
  const undo = installed?.modBackup && (
    <UndoMods
      base={base}
      backup={installed.modBackup}
      config={!!installed.modConfigHash}
      offline={offline}
      done={done}
    />
  );
  const modCount = mods.data ? jars.length + (mods.data.more ? '+' : '') + ' JARs' : 'Installed mods';

  return (
    <>
      {!controls.curseforge && !controls.modrinth && (
        <Alert>Both catalogs are disabled. Server files and backups remain available.</Alert>
      )}
      {section === 'Overview' && (
        <>
          <section className='cf-installed cf-line cf-wrap'>
            {pack && <Art src={pack.logo} cls='cf-album' />}
            <div className='cf-grow'>
              <small className='cf-pack-source'>
                {installed
                  ? installed.project === 'standalone'
                    ? 'Server profile'
                    : installed.modrinth
                      ? 'Installed from Modrinth'
                      : installed.project === 'mrpack'
                        ? 'Local import'
                        : 'Installed from CurseForge'
                  : server.egg.name}
              </small>
              <h2>{installed?.name || 'Manage this server'}</h2>
              <p>
                {installed?.version || 'Install individual mods on your existing server or browse complete modpacks.'}
              </p>
              {installed && installed.project !== 'standalone' && (
                <Tags tags={Array.isArray(installed.tags) ? installed.tags : []} />
              )}
              {installed?.manifest && typeof installed.count === 'number' && (
                <small>
                  Manifest · {installed.count} JARs installed ·{' '}
                  {(installed.skipped ?? 0) + (installed.clientExcluded ?? 0)} excluded
                </small>
              )}
            </div>
            <Group gap='xs'>
              {installed && installed.project !== 'standalone' && <PlayerSetup installed={installed} pack={pack} />}
              {pack && (
                <Button variant='default' onClick={() => open(pack)}>
                  All versions
                </Button>
              )}
              {controls.modrinth && controls.imports && (
                <ArchiveImport installed={installed} managed={managed} done={done} />
              )}
            </Group>
          </section>
          <div className='cf-overview'>
            <div className='cf-inventory'>
              <div className='cf-line cf-wrap'>
                <h3>Installed mods</h3>
                <small>{mods.data && modCount}</small>
                <Button className='cf-right' variant='subtle' onClick={() => select('Mods')}>
                  View all
                </Button>
              </div>
              <Group gap='xs' mb='xs'>
                <TextInput
                  className='cf-grow'
                  aria-label='Filter installed mods'
                  placeholder='Find an installed mod'
                  leftSection={<IconSearch size={16} />}
                  value={term}
                  onChange={(e) => {
                    setTerm(e.currentTarget.value);
                    show(20);
                  }}
                />
                {modActions}
                {undo}
              </Group>
              {sourceStatus}
              {mods.error ? (
                <Fail error={mods.error} retry={mods.refetch} />
              ) : folders.isLoading || mods.isLoading ? (
                <Loader size='sm' />
              ) : !jars.length ? (
                <p>No JARs found. Choose Install a mod to search the selected source.</p>
              ) : !filtered.length ? (
                <p>No installed mods match this search.</p>
              ) : (
                filtered.slice(0, 6).map((f) => (
                  <div className='cf-row cf-file' key={f.name}>
                    <IconPackage size={18} />
                    <div className='cf-grow'>{f.name}{label(f.name)}</div>
                    <small>{f.name.endsWith('.disabled') ? 'Disabled' : size(f.size)}</small>
                  </div>
                ))
              )}
            </div>
            <div className='cf-side'>
              {installed && installed.project !== 'standalone' && (
                <section>
                  <h3>Pack updates</h3>
                  {pack &&
                    (update ? (
                      <>
                        <p>{update.version}</p>
                        <Button disabled={busy} onClick={() => review({ pack, release: update })}>
                          Review update
                        </Button>
                      </>
                    ) : (
                      <p>No matching update on the latest release page.</p>
                    ))}
                  {controls.curseforge && installed.project !== 'mrpack' && (
                    <Button
                      variant='default'
                      onClick={refresh}
                      loading={loading}
                      leftSection={<IconRefresh size={15} />}
                    >
                      Check for updates
                    </Button>
                  )}
                  {controls.modrinth && installed?.modrinth && (
                    <ModrinthUpdates
                      key={installed.file}
                      installed={installed}
                      folders={managed}
                      done={done}
                      url={'/api/client/servers/' + uuid + '/extensions/in.brainafk.modpacks'}
                    />
                  )}

                  {installed.project === 'mrpack' && !installed.modrinth && (
                    <p>Import a newer .mrpack archive to update this local installation.</p>
                  )}
                  {((installed.project !== 'mrpack' && !controls.curseforge) ||
                    (installed.modrinth && !controls.modrinth)) && <p>The administrator disabled this catalog.</p>}
                </section>
              )}
              <div className='cf-shortcuts'>
                <h3>Server tools</h3>
                <button onClick={() => select('Runtime')}>
                  <IconSettings />
                  <span>
                    <strong>Java &amp; loader</strong>
                    <small>Set up the runtime and verify startup</small>
                  </span>
                  <IconChevronRight />
                </button>
                <button onClick={() => select('Backups')}>
                  <IconArchive />
                  <span>
                    <strong>Backups &amp; recovery</strong>
                    <small>Restore a pack or undo mod changes</small>
                  </span>
                  <IconChevronRight />
                </button>
                <button onClick={() => select('History')}>
                  <IconHistory />
                  <span>
                    <strong>Activity history</strong>
                    <small>Review recent changes and failures</small>
                  </span>
                  <IconChevronRight />
                </button>
              </div>
            </div>
          </div>
        </>
      )}
      {section === 'Mods' && (
        <div className='cf-line cf-wrap cf-sectionbar'>
          <h2>Installed mods</h2>
          <Group className='cf-right' gap='xs'>
            {modActions}
            {(!!projectLinks.length || (installed && (controls.curseforge || controls.modrinth) && controls.addons)) && (
              <ProjectLinks base={base} installed={installed} links={projectLinks} inventory={inventory}
                controls={controls} />
            )}
            {undo}
            <Link className='cf-link' to={root + '/files'}>
              <IconFolder size={16} /> Files
            </Link>
          </Group>
        </div>
      )}
      {section === 'History' && <h2>Activity history</h2>}
      {section === 'Backups' && (
        <>
          <div className='cf-line cf-wrap'>
            <h2>Backups &amp; recovery</h2>
            <Link className='cf-link cf-right' to={root + '/backups'}>
              World backups <IconArrowUpRight size={15} />
            </Link>
          </div>
          <div className='cf-line cf-wrap cf-sectionbar'>
            <div className='cf-line cf-wrap'>
              {['Pack backups', 'Mod backups'].map((label) => (
                <button
                  key={label}
                  className='cf-tab'
                  aria-pressed={label === backupTab}
                  onClick={() => {
                    inspect('');
                    chooseBackup(label);
                  }}
                >
                  {label}
                </button>
              ))}
            </div>
            <div className='cf-right'>
              {backupTab === 'Mod backups'
                ? undo
                : installed?.backup && (
                    <Button
                      color='orange'
                      variant='light'
                      disabled={busy || !backups?.some((b) => b.name === '.cf-backup-' + installed.backup)}
                      onClick={() => review({ action: 'restore', backup: installed.backup! })}
                    >
                      Restore previous
                    </Button>
                  )}
            </div>
          </div>
        </>
      )}
      {section === 'Runtime' && <Runtime installed={installed} done={done} />}
      {folders.error && <Fail error={folders.error} retry={folders.refetch} />}
      {folders.data?.more && <Alert>Only the first 1,000 root entries are shown.</Alert>}
      <Modal
        opened={!!mod}
        onClose={() => !toggle.isPending && chooseMod('')}
        title={mod.endsWith('.disabled') ? 'Enable mod?' : 'Disable mod?'}
      >
        <strong style={{ overflowWrap: 'anywhere' }}>{mod}</strong>
        <p>
          This renames the JAR in /mods. Check dependencies and back up your world before starting. A pack update can
          replace this change.
        </p>
        {toggle.error && <Alert color='red'>{httpErrorToHuman(toggle.error)}</Alert>}
        <Group justify='flex-end'>
          <Button variant='default' onClick={() => chooseMod('')} disabled={toggle.isPending}>
            Cancel
          </Button>
          <Button loading={toggle.isPending} disabled={busy || !offline} onClick={() => toggle.mutate()}>
            Confirm rename
          </Button>
        </Group>
      </Modal>
      {section === 'Mods' && !offline && <Alert>Stop the server to enable or disable mods.</Alert>}
      {section === 'Mods' && (
        <>
          {mods.isFetching || folders.isFetching ? (
            <Loader />
          ) : mods.error ? (
            <Fail error={mods.error} retry={mods.refetch} />
          ) : !hasMods || !jars.length ? (
            <p>No mod JARs found in /mods.</p>
          ) : (
            <>
              <div className='cf-line cf-wrap'>
                <h3>{jars.length} mod files</h3>
                <small>{size(jars.reduce((a, f) => a + f.size, 0))}</small>
                <TextInput
                  className='cf-right'
                  placeholder='Find a JAR'
                  aria-label='Search installed files'
                  value={term}
                  onChange={(e) => {
                    setTerm(e.currentTarget.value);
                    show(20);
                  }}
                  leftSection={<IconSearch size={16} />}
                />
                {enabled && (
                  <Select
                    aria-label='Filter by catalog match'
                    w={146}
                    data={['All sources', 'CurseForge', 'Modrinth', 'Both', 'Unmatched']}
                    value={filter}
                    allowDeselect={false}
                    onChange={(v) => { setFilter(v || 'All sources'); show(20); }}
                  />
                )}
                <Select
                  aria-label='Order mods'
                  w={120}
                  data={['Name', 'Size', 'Modified']}
                  value={sort}
                  allowDeselect={false}
                  onChange={order}
                />
              </div>
              {sourceStatus}
              {enabled && <small>Badges show exact catalog matches. “Installed from” uses the saved download record.</small>}
              {mods.data?.more && <Alert>Showing the first 1,000 directory entries.</Alert>}
              <div>
                {filtered.slice(0, limit).map((f) => (
                  <div key={f.name} className='cf-row cf-jar'>
                    <IconPackage size={17} />
                    <div className='cf-grow'>{f.name}{label(f.name)}</div>
                    <small>{date(f.modified.toISOString())}</small>
                    <span>{size(f.size)}</span>
                    <Button
                      size='compact-xs'
                      variant='subtle'
                      disabled={!offline || busy || f.symlink || !f.name.match(/\.jar(\.disabled)?$/)}
                      onClick={() => {
                        toggle.reset();
                        chooseMod(f.name);
                      }}
                    >
                      {f.name.endsWith('.disabled') ? 'Enable' : 'Disable'}
                    </Button>
                  </div>
                ))}
                {!filtered.length && <p>No matching mod files.</p>}
              </div>
              {filtered.length > limit && (
                <Button variant='light' onClick={() => show(limit + 30)}>
                  Show more
                </Button>
              )}
            </>
          )}
        </>
      )}
      {section === 'Backups' && backupTab === 'Mod backups' && (
        <div>
          <p>
            Stop the server before cleanup. Backups linked to active or saved installations are protected. Trash
            retention follows server settings.
          </p>
          {modBackups?.map((b) => {
            const backup = b.name.slice(-36);
            const configs = b.name.startsWith('.cf-mod-config-');
            return (
              <div key={b.name} className='cf-row cf-wrap'>
                <IconArchive />
                <div className='cf-grow'>
                  <strong>
                    {configs ? 'Mods and settings' : 'Mods only'} · {b.modified.toLocaleString()}
                  </strong>
                  <small style={{ overflowWrap: 'anywhere' }}>{backup}</small>
                </div>
                <Link className='cf-link' to={root + '/files?directory=' + encodeURIComponent('/' + b.name)}>
                  Files <IconArrowUpRight size={14} />
                </Link>
                {backup === installed?.modBackup ? (
                  <strong>Used by Undo</strong>
                ) : (
                  <Button
                    size='xs'
                    color='red'
                    variant='light'
                    disabled={busy || !offline}
                    onClick={() => review({ action: 'trash', backup, scope: configs ? 'mods_config' : 'mods' })}
                  >
                    Move to Trash
                  </Button>
                )}
              </div>
            );
          })}
          {!modBackups?.length && !folders.isLoading && !folders.error && <p>No retained mod folders.</p>}
        </div>
      )}
      {section === 'Backups' && backupTab === 'Pack backups' && (
        <div>
          <p>
            Snapshots share server disk space and exclude worlds. Select one to check its release and folders. Restoring
            it saves the current folders as another backup.
          </p>
          {backups?.map((b) => {
            const backup = b.name.slice('.cf-backup-'.length),
              previous = backup === installed?.backup;
            const open = selected === backup,
              data = open ? snapshot.data : undefined;
            return (
              <div key={b.name}>
                <div className='cf-row cf-wrap'>
                  <IconArchive />
                  <div className='cf-grow'>
                    <strong>
                      {previous ? 'Previous folders' : 'Snapshot'} · {b.modified.toLocaleString()}
                    </strong>
                    <small style={{ overflowWrap: 'anywhere' }}>{backup}</small>
                  </div>
                  <Link className='cf-link' to={root + '/files?directory=' + encodeURIComponent('/' + b.name)}>
                    Files <IconArrowUpRight size={14} />
                  </Link>
                  <Button size='xs' variant='light' aria-expanded={open} onClick={() => inspect(open ? '' : backup)}>
                    {open ? 'Close' : 'Inspect'}
                  </Button>
                </div>
                {open && (
                  <div className='cf-managed'>
                    {snapshot.isFetching ? (
                      <Loader size='sm' />
                    ) : snapshot.error ? (
                      <Fail error={snapshot.error} retry={snapshot.refetch} />
                    ) : (
                      data && (
                        <>
                          <strong>
                            {data.installed?.version || (data.folders.length ? 'Untracked folders' : 'Empty snapshot')}
                          </strong>
                          <div className='cf-tags'>
                            {data.folders.map((f) => (
                              <span key={f}>{f}</span>
                            ))}
                          </div>
                          <details>
                            <summary style={{ cursor: 'pointer' }}>
                              JAR filename changes on restore · {data.added.length} added · {data.removed.length}{' '}
                              removed
                            </summary>
                            <div style={{ maxHeight: 250, overflow: 'auto', overflowWrap: 'anywhere' }}>
                              {data.added.map((f) => (
                                <div key={f} className='cf-ok'>
                                  + {f}
                                </div>
                              ))}
                              {data.removed.map((f) => (
                                <div key={f}>− {f}</div>
                              ))}
                              <small>
                                Compares names only. Files with identical names can have different contents.
                              </small>
                            </div>
                          </details>
                          <Group>
                            {(data.installed || previous) && (
                              <Button
                                size='xs'
                                disabled={busy}
                                onClick={() => review({ action: 'restore', backup, snapshot: data.installed })}
                              >
                                Restore snapshot
                              </Button>
                            )}
                            {!previous && (
                              <Button
                                size='xs'
                                color='red'
                                variant='light'
                                disabled={busy}
                                onClick={() => review({ action: 'trash', backup, snapshot: data.installed })}
                              >
                                Move to Trash
                              </Button>
                            )}
                          </Group>
                        </>
                      )
                    )}
                  </div>
                )}
              </div>
            );
          })}
          {!backups?.length && !folders.isLoading && <p>No retained pack folders.</p>}
        </div>
      )}
      {section === 'History' && (
        <div>
          {history.isLoading && <Loader />}
          {history.error && <Fail error={history.error} retry={history.refetch} />}
          {history.data?.data.map((a, i) => {
            const data = a.data as {
              failed?: boolean;
              request?: {
                files?: number[] | { versions: string[] };
                file?: number;
                project?: number;
                action?: string;
                name?: string;
              };
            } | null;
            return (
              <div key={i} className='cf-row'>
                <IconHistory />
                <div className='cf-grow'>
                  <strong>
                    {data?.request?.action === 'addon'
                      ? data.request.files
                        ? Array.isArray(data.request.files)
                          ? 'CurseForge · ' + data.request.files.length + ' selected'
                          : 'Modrinth · ' + data.request.files.versions.length + ' selected'
                        : 'Add mod · ' + data.request.project
                      : data?.request?.action === 'undomods'
                        ? 'Mod rollback'
                        : data?.request?.action === 'import'
                          ? 'Modrinth import · ' + data.request.name
                          : data?.request?.action === 'toggle'
                            ? 'Mod toggle · ' + data.request.name
                            : data?.request?.action === 'verify'
                              ? 'Startup check'
                              : data?.request?.action === 'trash'
                                ? 'Backup moved to Trash'
                                : data?.request?.action === 'recover'
                                  ? 'Interrupted change recovery'
                                  : data?.request?.action === 'restore'
                                    ? 'Folder restore'
                                    : 'Pack install · ' + data?.request?.project + ' / ' + data?.request?.file}
                  </strong>
                  <small>{a.created.toLocaleString()}</small>
                </div>
                <span className={data?.failed ? 'cf-failed' : 'cf-ok'}>{data?.failed ? 'Failed' : 'Completed'}</span>
              </div>
            );
          })}
          {history.data && !history.data.total && <p>No pack changes recorded.</p>}
        </div>
      )}
    </>
  );
}

function PlayerSetup({ installed, pack }: { installed: Receipt; pack?: Pack }) {
  const [opened, open] = useState(false);
  const link = playerRelease(installed, pack);
  const tags = Array.isArray(installed.tags) ? installed.tags.filter((t) => typeof t === 'string') : [];
  const games = [...new Set(tags.filter((t) => gameVersion([t])))];
  const loaders = [...new Set(tags.filter((t) => loader([t])))];
  return (
    <>
      <Button variant='light' onClick={() => open(true)}>
        Player setup
      </Button>
      <Modal opened={opened} onClose={() => open(false)} title='Player setup' centered size='md'>
        <div className='cf cf-managed'>
          <strong>{installed.version}</strong>
          <div className='cf-tags'>
            {games.map((g) => (
              <span key={g}>Minecraft {g}</span>
            ))}
            {loaders.map((l) => (
              <span key={l}>
                {l} {typeof installed.required === 'string' ? installed.required : ''}
              </span>
            ))}
          </div>
          <p>
            These are the pack’s published requirements. Check the server console for the running versions. Server-only
            packs may allow a vanilla client.
          </p>
          {link ? (
            <>
              <p>
                If the pack requires client mods, share this release page with players. Install the matching client
                release in a separate launcher instance.
              </p>
              <Group>
                <a className='cf-link' href={link} target='_blank' rel='noreferrer'>
                  Open release <IconArrowUpRight size={15} />
                </a>
                <CopyButton value={link}>
                  {({ copied, copy }) => (
                    <Button size='xs' onClick={copy}>
                      {copied ? 'Link copied' : 'Copy release link'}
                    </Button>
                  )}
                </CopyButton>
              </Group>
            </>
          ) : (
            <Alert>Release link unavailable. Check the original pack source for the matching client files.</Alert>
          )}
          <small>Server files can omit client mods. Keep the server directory and its configuration private.</small>
        </div>
      </Modal>
    </>
  );
}
