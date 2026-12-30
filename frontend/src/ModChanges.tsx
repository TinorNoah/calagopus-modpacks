import { Alert, Button, Checkbox, Group, Loader, Modal, Stack, Text, TextInput } from '@mantine/core';
import { useMutation, useQueries, useQuery } from '@tanstack/react-query';
import { useContext, useState } from 'react';
import { axiosInstance, httpErrorToHuman } from '@/api/axios.ts';
import { Fail } from './Catalog';
import { date, size } from './data';
import { combineUpdates, modSelection, provider, type Inventory, type Release, type Scan } from './sources';
import { Sources } from './Provider';

type Props = { base: string; offline: boolean; done: () => void };
type Plan = { digest: string; changes: { name: string; old: string | null; bytes: number; dependency: boolean; source: string }[] };

export function ModChanges({
  base,
  offline,
  done,
  ids,
  profile,
  installing,
}: { ids: (number | string)[]; profile?: [string, string]; installing?: boolean } & Props) {
  const { name, files } = modSelection(ids);
  const [checked, confirm] = useState(false);
  const review = useQuery({
    queryKey: [base, 'mod-review', files, profile],
    queryFn: async () => (await axiosInstance.post<Plan>(base + '/mods', profile ? { profile, files } : files)).data,
    retry: false,
    gcTime: 0,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  const plan = review.data;
  const apply = useMutation({
    mutationFn: () => axiosInstance.post(base, { action: 'addon', files, profile, digest: plan?.digest }),
    onSuccess: done,
  });
  if (review.error) return <Fail error={review.error} retry={review.refetch} />;
  if (!plan)
    return (
      <Group>
        <Loader size='sm' />
        Checking installed files and dependencies…
      </Group>
    );
  return (
    <Stack>
      <Group justify='space-between'>
        <strong>
          {plan.changes.length} {plan.changes.length === 1 ? 'file' : 'files'}
        </strong>
        {name === 'combined' && <strong>One backup · One undo</strong>}
        <Text size='sm'>{size(plan.changes.reduce((sum, c) => sum + c.bytes, 0))} download</Text>
      </Group>
      <div style={{ maxHeight: 285, overflowY: 'auto', overflowWrap: 'anywhere' }}>
        {plan.changes.map((c) => (
          <div className='cf-row' key={c.name}>
            <div className='cf-grow'>
              <span className='cf-release'>
                <strong>{c.name}</strong>
                <span className='cf-origin'>
                  <span data-match={c.source === 'Modrinth' ? 'mr' : 'cf'}>{c.source}</span>
                </span>
              </span>
              <small>{c.old ? 'Replaces ' + c.old : c.dependency ? 'Required dependency' : 'New mod'}</small>
            </div>
          </div>
        ))}
      </div>
      <Alert color='orange'>
        Allow space for a backup of /mods and /config. Undo restores both folders, including settings. Unidentified
        files and version-specific dependencies need manual review. Pack updates may replace these changes.
      </Alert>
      <Checkbox
        label='I trust these files and have a backup.'
        checked={checked}
        onChange={(e) => confirm(e.currentTarget.checked)}
      />
      {!offline && <Text>Stop the server to apply changes.</Text>}
      {apply.error && <Alert color='red'>{httpErrorToHuman(apply.error)}</Alert>}
      <Button
        disabled={!checked || !offline || review.isFetching}
        loading={apply.isPending}
        onClick={() => apply.mutate()}
      >
        {installing ? 'Install mod from ' + name : 'Apply ' + name + ' updates'}
      </Button>
    </Stack>
  );
}

export function ModUpdates({ inventory, ...props }: Props & { inventory?: Inventory }) {
  const { cf, mr } = useContext(Sources);
  const [opened, open] = useState(false);
  const [selected, select] = useState<Release[]>([]);
  const [review, setReview] = useState(false);
  const [term, search] = useState('');
  const catalogs = [cf && 'CurseForge', mr && 'Modrinth'].filter(Boolean);
  const queries = useQueries({
    queries: catalogs.map((name) => ({
      queryKey: [props.base, 'mod-scan', name],
      queryFn: async () => (await axiosInstance.post<Scan>(props.base + '/mods', name === 'Modrinth' ? { versions: [] } : [])).data,
      enabled: opened,
      retry: false,
      gcTime: 0,
      refetchOnWindowFocus: false,
      refetchOnReconnect: false,
    })),
  });
  const failed = catalogs.filter((_, i) => queries[i].error);
  const busy = queries.some((q) => q.isFetching);
  const scans = queries.flatMap((q) => q.data && !q.error ? [q.data] : []);
  const { updates, unchanged, unknown } = combineUpdates(scans, inventory);
  const ids = selected.map((r) => r.file);
  const batch = selected.length ? modSelection(ids).name : null;
  const matches = (s: string) => s.toLowerCase().includes(term.trim().toLowerCase());
  const visible = updates.filter(({ best }) => matches(best.old) || matches(best.name));
  const reset = () => {
    select([]);
    setReview(false);
  };
  return (
    <>
      <Button variant='light' onClick={() => open(true)}>Check mod updates</Button>
      <Modal
        opened={opened}
        onClose={() => { open(false); reset(); search(''); }}
        title={review ? 'Review ' + batch + ' updates' : 'Mod updates'}
        size='xl'
      >
        <Stack className='cf' gap='sm'>
          {review ? (
            <>
              <Button variant='default' onClick={() => setReview(false)}>Back to selection</Button>
              <ModChanges {...props} ids={ids} />
            </>
          ) : busy || (!scans.length && !failed.length) ? (
            <Group><Loader size='sm' />Checking {catalogs.join(' and ')} for compatible releases…</Group>
          ) : (
            <>
              {!!failed.length && (
                <Alert color='orange'>
                  {failed.join(' and ')} unavailable. Results may be incomplete.
                  <Button ml='xs' size='compact-xs' variant='light' onClick={() => {
                    reset();
                    for (const q of queries) void q.refetch();
                  }}>Retry</Button>
                </Alert>
              )}
              {!!scans.length && (
                <>
                  <Group justify='space-between'>
                    <strong>{updates.length} available · {unchanged.length} without updates · {unknown.length} unmatched</strong>
                    <Text size='sm' c='dimmed'>{catalogs.filter((c) => !failed.includes(c)).join(' + ')}</Text>
                  </Group>
                  <Text size='sm' c='dimmed'>
                    Latest stable releases by publication date for your Minecraft version and loader.
                    Choose up to 20 updates across both sources. One backup covers the entire selection.
                  </Text>
                  <TextInput placeholder='Search installed mods and releases' aria-label='Search updates'
                    value={term} onChange={(e) => search(e.currentTarget.value)} />
                  <div className='cf-updates'>
                    {visible.map(({ best, mirror }) => {
                      const picked = selected.find((r) => r.old === best.old);
                      const release = picked || best;
                      return (
                        <Checkbox
                          key={best.old}
                          label={<span className='cf-release'>
                            <strong>{release.name}</strong>
                            <span className='cf-origin'>
                              <span data-match={typeof release.file === 'number' ? 'cf' : 'mr'}>{provider(release)}</span>
                              {mirror && <span>Same file on both</span>}
                              {date(release.date)}
                            </span>
                          </span>}
                          description={'Installed · ' + best.old}
                          checked={!!picked}
                          disabled={!picked && selected.length >= 20}
                          onChange={(e) => select(e.currentTarget.checked ? [...selected, best] : selected.filter((r) => r.old !== best.old))}
                        />
                      );
                    })}
                    {!visible.length && <Text size='sm'>No matching updates.</Text>}
                    {([[unchanged, 'No newer compatible release found'], [unknown, 'Unmatched JARs']] as const).map(([list, label]) => {
                      const names = list.filter(matches);
                      return names.length > 0 && (
                        <details key={String(label)}>
                          <summary>{label} ({names.length})</summary>
                          {names.map((n) => <Text size='xs' key={n}>{n}</Text>)}
                        </details>
                      );
                    })}
                  </div>
                  {!!updates.length && <Group justify='space-between'>
                    {batch && <Button variant='subtle' onClick={reset}>Clear selection</Button>}
                    <Button disabled={!batch} onClick={() => setReview(true)}>
                      {batch ? 'Review ' + batch + ' updates (' + selected.length + ')' : 'Review selected'}
                    </Button>
                  </Group>}
                </>
              )}
            </>
          )}
        </Stack>
      </Modal>
    </>
  );
}

export function UndoMods({ base, backup, config, offline, done }: Props & { backup: string; config: boolean }) {
  const restore = useMutation({
    mutationFn: () => axiosInstance.post(base, { action: 'undomods', backup }),
    onSuccess: done,
  });
  return (
    <>
      <Button
        variant='default'
        disabled={!offline}
        loading={restore.isPending}
        onClick={() => {
          if (
            window.confirm(
              config
                ? 'Restore /mods and /config? This reverses later mod and settings edits. Current folders stay in a separate backup. Worlds are excluded.'
                : 'Restore the previous /mods folder? This reverses later JAR edits and toggles. Current mods stay in a separate backup.',
            )
          )
            restore.mutate();
        }}
      >
        Undo mod changes
      </Button>
      {restore.error && <Alert color='red'>{httpErrorToHuman(restore.error)}</Alert>}
    </>
  );
}
