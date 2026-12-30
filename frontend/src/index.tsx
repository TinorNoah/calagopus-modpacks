import { faCubes } from '@fortawesome/free-solid-svg-icons';
import { Alert, Button, Group, Loader, PasswordInput, Switch, Select, Stack, Text, Title } from '@mantine/core';
import {
  IconBookmark,
  IconCompass,
  IconCube,
  IconRefresh,
  IconPackage,
  IconSettings,
  IconArchive,
  IconHistory,
  IconLayoutDashboard,
} from '@tabler/icons-react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useRef, useState } from 'react';
import { Extension, type ExtensionContext } from 'shared';
import { axiosInstance, httpErrorToHuman } from '@/api/axios.ts';
import ServerContentContainer from '@/elements/containers/ServerContentContainer.tsx';
import { safeLocalStorageGet, safeLocalStorageSet } from '@/lib/safeStorage.ts';
import { useServerStore } from '@/stores/server.ts';
import { ProjectLinks } from './ProjectLinks';
import { AddMod } from './AddMod';
import { Catalog, Fail } from './Catalog';
import {
  type Controls,
  type Status,
  type Pack,
  type Review,
  get,
  key,
  releases,
  savedPacks,
  sortBy,
  suggested,
} from './data';
import { Details, Confirm } from './Details';
import { ArchiveImport, Library } from './Library';
import { Modrinth } from './Modrinth';
import { Sources, ProviderSwitch } from './Provider';

function Policy({ current, locked, refresh }: { current: Controls; locked: boolean; refresh: () => Promise<unknown> }) {
  const [draft, edit] = useState<Controls | null>(null);
  const [saving, setSaving] = useState(false);
  const [message, notify] = useState('');
  const [error, fail] = useState('');
  const value = draft ?? current;
  const changed = (Object.keys(current) as (keyof Controls)[]).some((k) => current[k] !== value[k]);
  async function save() {
    setSaving(true);
    fail('');
    try {
      await axiosInstance.post('/api/admin/extensions/in.brainafk.modpacks/policy', value);
      await refresh();
      edit(null);
      notify('Policy saved for all servers.');
    } catch (err) {
      fail(httpErrorToHuman(err));
    } finally {
      setSaving(false);
    }
  }
  function option(id: keyof Controls, label: string, description: string, disabled = false) {
    return (
      <Switch
        label={label}
        description={description}
        checked={(id === 'adminOnly' && locked) || value[id]}
        disabled={disabled || saving}
        onChange={(e) => {
          edit({ ...value, [id]: e.currentTarget.checked });
          notify('');
          fail('');
        }}
      />
    );
  }
  return (
    <Stack gap='md'>
      {option('curseforge', 'CurseForge', 'Browse server packs and check for updates with your panel key.')}
      {option(
        'addons',
        'Individual mod installs',
        'Allow individual mods and updates from enabled catalogs.',
        !value.curseforge && !value.modrinth,
      )}
      {option('modrinth', 'Modrinth', 'Browse packs and check for updates through Modrinth.')}
      {option(
        'imports',
        'Local .mrpack imports',
        'Inspect and install uploaded packs. Requires Modrinth for dependencies.',
        !value.modrinth,
      )}
      {option(
        'adminOnly',
        'Administrators only',
        locked ? 'Enforced by MODPACKS_ADMIN_ONLY on the host.' : 'Limit the manager to unrestricted administrators.',
        locked,
      )}
      <Text size='sm' c='dimmed'>
        Disabling a catalog pauses its scheduled updates. Existing files and backups stay in place.
      </Text>
      <Group>
        <Button loading={saving} disabled={!changed} onClick={save}>
          Save policy
        </Button>
        <Button
          variant='default'
          disabled={!changed || saving}
          onClick={() => {
            edit(null);
            fail('');
          }}
        >
          Discard
        </Button>
        {message && (
          <Text role='status' size='sm' c='teal'>
            {message}
          </Text>
        )}
      </Group>
      {error && <Alert color='red'>{error}</Alert>}
    </Stack>
  );
}

function Admin() {
  const input = useRef<HTMLInputElement>(null);
  const [pending, setPending] = useState<'save' | 'remove' | null>(null);
  const [notice, setNotice] = useState<{ color: string; text: string } | null>(null);
  async function changeKey(action: 'save' | 'remove') {
    if (pending) return;
    if (
      action === 'remove' &&
      !window.confirm('Remove the panel key? CurseForge will require a host key to keep working.')
    )
      return;
    setPending(action);
    setNotice(null);
    try {
      await axiosInstance.post(
        '/api/admin/extensions/in.brainafk.modpacks/key',
        action === 'save' ? { action, key: input.current?.value.trim() } : { action },
      );
      if (input.current) input.current.value = '';
      setNotice({ color: 'teal', text: action === 'save' ? 'Key verified and saved.' : 'Panel key removed.' });
      await health.refetch();
    } catch (error) {
      setNotice({ color: 'red', text: httpErrorToHuman(error) });
    } finally {
      setPending(null);
    }
  }
  const health = useQuery({
    queryKey: ['modpacks-health'],
    queryFn: () =>
      get<{
        keySource: 'panel' | 'environment' | 'missing';
        canManageKey: boolean;
        policy: {
          controls: Controls;
          hostLock: boolean;
          adminOnly: boolean;
          daily: number | null;
          time: string | null;
        };
        version: string;
        folders: string[];
        ok: boolean;
        error: string;
      }>('/api/admin/extensions/in.brainafk.modpacks/health'),
    retry: false,
    refetchOnWindowFocus: false,
  });
  const [sort, choose] = useState(safeLocalStorageGet('cf.sort') || '2');
  return (
    <Stack maw={740}>
      <Group>
        <Title order={2}>CurseForge Modpacks</Title>
        <Button
          variant='default'
          disabled={!!pending || health.data?.policy.controls.curseforge === false}
          loading={health.isFetching}
          onClick={() => health.refetch()}
          leftSection={<IconRefresh size={16} />}
        >
          Test connection
        </Button>
      </Group>
      {health.error && <Fail error={health.error} retry={health.refetch} />}
      {health.data && (
        <>
          <Alert color={!health.data.policy.controls.curseforge ? 'gray' : health.data.ok ? 'teal' : 'red'}>
            {!health.data.policy.controls.curseforge
              ? 'CurseForge disabled'
              : health.data.ok
                ? 'CurseForge API connected'
                : health.data.error}{' '}
            · v{health.data.version}
          </Alert>
          <Title order={4}>CurseForge API key</Title>
          <Text size='sm'>
            Active source ·{' '}
            {
              { panel: 'Encrypted panel key', environment: 'Host environment', missing: 'No key configured' }[
                health.data.keySource
              ]
            }
          </Text>
          {health.data.canManageKey ? (
            <form
              autoComplete='off'
              onSubmit={(event) => {
                event.preventDefault();
                void changeKey('save');
              }}
            >
              <Stack gap='sm'>
                <PasswordInput
                  ref={input}
                  label={health.data.keySource === 'panel' ? 'Replacement API key' : 'Your API key'}
                  description='Used by all servers on this panel. A verified key overrides CURSEFORGE_API_KEY until removed.'
                  placeholder='Paste your CurseForge API key'
                  autoComplete='new-password'
                  required
                  maxLength={512}
                  disabled={!!pending}
                />
                <Group>
                  <Button type='submit' loading={pending === 'save'} disabled={!!pending || health.isFetching}>
                    Verify and save
                  </Button>
                  {health.data.keySource === 'panel' && (
                    <Button
                      type='button'
                      variant='subtle'
                      color='red'
                      loading={pending === 'remove'}
                      disabled={!!pending || health.isFetching}
                      onClick={() => changeKey('remove')}
                    >
                      Remove panel key
                    </Button>
                  )}
                </Group>
                {notice && (
                  <Text role='status' size='sm' c={notice.color}>
                    {notice.text}
                  </Text>
                )}
              </Stack>
            </form>
          ) : (
            <Text size='sm'>Only unrestricted administrators can change the panel key.</Text>
          )}
          <Title order={4}>Hosting policy</Title>
          {health.data.canManageKey && (
            <Policy
              current={health.data.policy.controls}
              locked={health.data.policy.hostLock}
              refresh={health.refetch}
            />
          )}
          <Text size='sm'>
            Access ·{' '}
            {health.data.policy.adminOnly
              ? 'Unrestricted administrators only'
              : 'Server owners and unrestricted administrators'}
          </Text>
          <Text size='sm'>
            Daily updates ·{' '}
            {health.data.policy.daily === null
              ? 'Invalid configuration. Updates disabled.'
              : health.data.policy.daily + ' enabled servers at ' + health.data.policy.time + ' UTC'}
          </Text>
          <Text size='sm'>
            Set MODPACKS_ADMIN_ONLY, MODPACKS_DAILY and MODPACKS_DAILY_TIME on the panel host. Only offline servers with
            matching owner, project, Minecraft version and loader are eligible.
          </Text>
          <Title order={4}>Managed folders</Title>
          <Text size='sm'>{health.data.folders.join(', ')}</Text>
        </>
      )}
      <Select
        label='Default catalog order'
        description='Saved for this browser'
        data={Object.entries(sortBy).map(([value, label]) => ({ value, label }))}
        allowDeselect={false}
        value={sort}
        onChange={(v) => {
          if (v) {
            choose(v);
            safeLocalStorageSet('cf.sort', v);
          }
        }}
      />
    </Stack>
  );
}
const mrKey = 'brainafk.modrinth.saved';
function readMr() {
  try {
    const ids: unknown = JSON.parse(safeLocalStorageGet(mrKey) || '[]');
    return Array.isArray(ids)
      ? [...new Set<string>(ids.filter((id) => typeof id === 'string' && /^[A-Za-z0-9]{1,32}$/.test(id)))]
      : [];
  } catch {
    return [];
  }
}
const sections = ['Overview', 'Mods', 'Runtime', 'Backups', 'History', 'Browse', 'Saved'] as const;
export type Section = (typeof sections)[number];

function Manager({ uuid }: { uuid: string }) {
  const url = '/api/client/servers/' + uuid + '/extensions/in.brainafk.modpacks';
  const query = useQueryClient();
  const power = useServerStore((s) => s.state);
  const server = useServerStore((s) => s.server);
  const [selected, select] = useState<Section | null>(null),
    [saved, save] = useState(savedPacks),
    [pack, open] = useState<Pack | null>(null),
    [review, ask] = useState<Review | null>(null);
  const [mrSaved, setMrSaved] = useState(readMr);
  const [preferMr, setShowMr] = useState(false);
  function bookmark(id: string) {
    const next = mrSaved.includes(id) ? mrSaved.filter((v) => v !== id) : [id, ...mrSaved];
    failed(!safeLocalStorageSet(mrKey, JSON.stringify(next)));
    setMrSaved(next);
    setShowMr(true);
  }
  const [storageError, failed] = useState(false);
  const status = useQuery({
    queryKey: [url],
    queryFn: () => get<Status>(url),
    refetchInterval: (r) => (r.state.data?.job.running ? 2300 : false),
    retry: false,
  });
  const cf = !!status.data?.controls.curseforge;
  const mr = !!status.data?.controls.modrinth;

  const home = 'Overview';
  const tab = !selected || (!cf && !mr && (selected === 'Browse' || selected === 'Saved')) ? home : selected;
  const catalog = tab === 'Browse' || tab === 'Saved';
  const showMr = mr && (!cf || preferMr);

  const count = (cf ? saved.length : 0) + (mr ? mrSaved.length : 0);
  const active = status.data?.installed || null;
  const info = useQuery(releases(url, cf && typeof active?.project === 'number' ? active.project : 0));
  const update = suggested(info.data, active);
  const job = status.data?.job;
  const [backupTab, chooseBackup] = useState('Pack backups');
  const [showResult, notify] = useState(false);
  useEffect(() => {
    if (job?.running) notify(true);
  }, [job?.running]);
  function toggle(p: Pack) {
    const next = saved.includes(p.id) ? saved.filter((id) => id !== p.id) : [p.id, ...saved];
    failed(!safeLocalStorageSet(key, JSON.stringify(next)));
    save(next);
    setShowMr(false);
  }
  const done = () => {
    notify(true);
    ask(null);
    open(null);
    if (catalog) select('Overview');
    if (status.data)
      query.setQueryData([url], {
        ...status.data,
        job: { running: true, message: 'Preparing pack change', failed: false },
      });
    for (const name of ['cf-root', 'cf-mods', 'cf-sources', 'cf-log']) void query.invalidateQueries({ queryKey: [name, uuid] });
    void status.refetch();
  };
  const busy = !!job?.running || !!status.error;
  return (
    <ServerContentContainer title='Modpacks' hideTitleComponent>
      <Sources.Provider value={{ cf, mr, modrinth: showMr, choose: setShowMr }}>
        <div className='cf cf-main'>
          <header className='cf-line cf-wrap cf-titlebar'>
            <IconCube size={27} className='cf-accent' />
            <h1>Mods &amp; modpacks</h1>
            <div className='cf-line cf-right cf-host'>
              <span>{server.name}</span>
              <span className='cf-power' data-state={power}>
                {power || 'Unknown'}
              </span>
            </div>
          </header>
          {status.data && (
            <nav className='cf-nav' aria-label='Pack manager'>
              {sections.map((label, i) => {
                if (i >= 5 && !cf && !mr) return null;
                const Icon = [
                  IconLayoutDashboard,
                  IconPackage,
                  IconSettings,
                  IconArchive,
                  IconHistory,
                  IconCompass,
                  IconBookmark,
                ][i];
                return (
                  <button className='cf-tab' key={label} aria-pressed={label === tab} onClick={() => select(label)}>
                    <Icon size={17} />
                    {label === 'Browse' ? 'Modpacks' : label}
                    {label === 'Saved' && count > 0 && <span>{count}</span>}
                    {label === 'Overview' && update && <span aria-label='Pack update available'>↑</span>}
                  </button>
                );
              })}
            </nav>
          )}
          {status.data && (cf || mr) && !busy && !status.data.recovery && (
            <div className='cf-market'>
              <div className='cf-market-label'>
                <strong>Download source</strong>
                <small>New mods and packs</small>
              </div>
              <ProviderSwitch counts={tab === 'Saved' ? [saved.length, mrSaved.length] : undefined} />

              <Group gap='xs' className='cf-install-actions'>
                {(cf || mr) && (
                  <Button variant='default' onClick={() => select('Browse')}>
                    Browse modpacks
                  </Button>
                )}
                <AddMod
                  base={url}
                  installed={active}
                  enabled={(cf || mr) && status.data.controls.addons}
                  offline={power === 'offline'}
                  done={() => {
                    done();
                    select('Mods');
                  }}
                />
              </Group>
            </div>
          )}
          {storageError && (
            <Alert color='orange'>Bookmarks are available until this tab closes. Browser storage is unavailable.</Alert>
          )}
          {status.error && <Fail error={status.error} retry={status.refetch} />}
          {status.isPending && <Loader />}
          {job?.message && (job.running || job.failed || showResult) && (
            <Alert
              role='status'
              withCloseButton={!job.running && !job.failed}
              onClose={() => notify(false)}
              color={job.failed ? 'red' : job.running ? 'blue' : 'teal'}
            >
              <Group>
                {job.running && <Loader size='xs' />}
                {job.message}
                {job.failed && status.data && cf && status.data.controls.addons && /project move \d+ → \d+/i.test(job.message) && (
                  <ProjectLinks base={url} installed={active} links={status.data.projectLinks || []} controls={status.data.controls} error={job.message} />
                )}
              </Group>
            </Alert>
          )}
          {status.data?.recovery && !job?.running && (
            <Alert color='orange' title='Interrupted pack change'>
              Keep the server offline. Recovery checks the active, staged and backup folders and reverses completed
              moves. Stop other file operations first.
              <Group mt='sm'>
                <Button color='orange' onClick={() => ask({ action: 'recover' })}>
                  Recover previous files
                </Button>
              </Group>
            </Alert>
          )}
          {status.data && !status.data.recovery && !job?.running && (
            <>
              {catalog && (
                <div className='cf-line cf-wrap cf-providers'>
                  <div className='cf-grow'>
                    <h2>{(tab === 'Saved' ? 'Saved on ' : 'Modpacks on ') + (showMr ? 'Modrinth' : 'CurseForge')}</h2>
                    <small>{tab === 'Saved' ? 'Bookmarks in this browser' : 'Complete packs for your server'}</small>
                  </div>

                  {tab === 'Browse' && mr && status.data.controls.imports && (
                    <ArchiveImport installed={active} managed={status.data.folders} done={done} />
                  )}
                </div>
              )}
              {catalog && showMr ? (
                <Modrinth
                  key={tab}
                  saved={mrSaved}
                  toggle={bookmark}
                  onlySaved={tab === 'Saved'}
                  url={url}
                  installed={active}
                  done={done}
                  folders={status.data.folders}
                />
              ) : !catalog ? (
                <>
                  {tab === 'Overview' && status.data.daily && (
                    <Alert>
                      Daily pack updates configured for {status.data.dailyTime} UTC. The server must be offline. Review
                      local changes before the update window.
                    </Alert>
                  )}
                  {tab === 'Overview' && info.error && <Fail error={info.error} retry={info.refetch} />}
                  <Library
                    projectLinks={status.data.projectLinks || []}
                    controls={status.data.controls}
                    managed={status.data.folders}
                    done={done}
                    installed={active}
                    info={info.data}
                    open={open}
                    review={ask}
                    busy={busy}
                    backupTab={backupTab}
                    chooseBackup={chooseBackup}
                    section={tab}
                    select={select}
                    refresh={() => info.refetch()}
                    loading={info.isFetching}
                  />
                </>
              ) : (
                <Catalog
                  key={tab}
                  url={url}
                  saved={saved}
                  onlySaved={tab === 'Saved'}
                  toggle={toggle}
                  open={open}
                  current={typeof active?.project === 'number' ? active.project : undefined}
                />
              )}
            </>
          )}
          {cf && pack && (
            <Details
              key={pack.id}
              url={url}
              pack={pack}
              saved={saved.includes(pack.id)}
              toggle={toggle}
              close={() => open(null)}
              review={ask}
              installed={active}
              busy={busy}
            />
          )}
          {review && status.data && (cf || !('release' in review)) && (
            <Confirm
              key={'release' in review ? review.release.id : review.action}
              url={url}
              item={review}
              status={status.data}
              close={() => ask(null)}
              done={done}
            />
          )}
        </div>
      </Sources.Provider>
    </ServerContentContainer>
  );
}
function Page() {
  const id = useServerStore((s) => s.server.uuid);
  return <Manager key={id} uuid={id} />;
}
class Modpacks extends Extension {
  public cardIcon = faCubes;
  public cardConfigurationPage = Admin;
  public initialize(ctx: ExtensionContext) {
    ctx.extensionRegistry.routes.addServerRoute({
      name: 'Modpacks',
      path: '/modpacks',
      icon: faCubes,
      element: Page,
      permission: 'files.read',
      exact: true,
    });
  }
}
export default new Modpacks();
