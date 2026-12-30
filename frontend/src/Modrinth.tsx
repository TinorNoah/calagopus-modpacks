import { Button, Group, Loader, Modal, Select, Stack, Text, TextInput } from '@mantine/core';
import { IconChevronRight, IconDownload, IconSearch } from '@tabler/icons-react';
import { useQuery, useIsMutating } from '@tanstack/react-query';
import { useState } from 'react';
import { Art, Fail, Save } from './Catalog';
import { get, date, fmt, loaders, gameVersion, loader, type Receipt } from './data';
import { ReviewArchive, type Preview } from './ImportPack';

type Props = { url: string; installed: Receipt | null; folders: string[]; done: () => void };
type Hit = {
  id: string;
  name: string;
  logo: string;
  image: string;
  description: string;
  updated: string;
  downloads: number;
  author?: string;
};
type Version = { id: string; name: string; games: string[]; loaders: string[]; published: string; channel: string };
type Project = { name: string; summary: string; versions: Version[] };
function useVersions(url: string, project: string) {
  return useQuery({
    queryKey: [url, 'modrinth', project],
    queryFn: () => get<Project>(url + '/modrinth', { project }),
    enabled: !!project,
    retry: false,
    staleTime: 60000,
  });
}
function Releases({
  project,
  close,
  initial = '',
  game = '',
  kind = '',
  ...props
}: Props & { project: string; close: () => void; initial?: string; game?: string; kind?: string }) {
  const { url, installed } = props;
  const [version, select] = useState(initial);
  const result = useVersions(url, project);
  const [compatible, filter] = useState(!!(game || kind));
  const versions = (result.data?.versions || []).filter(
    (v) => !compatible || ((!game || v.games.includes(game)) && (!kind || v.loaders.includes(kind))),
  );
  const preview = useQuery({
    queryKey: [url, 'modrinth', project, version],
    queryFn: () => get<Preview>(url + '/modrinth', { project, version }),
    enabled: !!version,
    retry: false,
    refetchOnWindowFocus: false,
  });
  const pending = useIsMutating({ mutationKey: [url, 'archive'] }) > 0;
  return (
    <Modal
      opened
      onClose={() => {
        if (!pending) close();
      }}
      title={'Modrinth · '+(result.data?.name || 'Releases')}
      size='lg'
      centered
    >
      <Stack className='cf'>
        {result.isLoading && <Loader />}
        {result.error && <Fail error={result.error} retry={result.refetch} />}
        {result.data && (
          <>
            <Text size='sm'>{result.data.summary}</Text>
            <Group justify='space-between'>
              <a
                className='cf-link'
                href={'https://modrinth.com/modpack/' + encodeURIComponent(project)}
                target='_blank'
                rel='noreferrer'
              >
                View on Modrinth ↗
              </a>
              {(kind || game) && (
                <Button
                  size='xs'
                  variant='light'
                  disabled={pending}
                  onClick={() => {
                    filter(!compatible);
                    select('');
                  }}
                >
                  {compatible ? 'All releases' : 'Match ' + game + ' ' + kind}
                </Button>
              )}
            </Group>
            {versions.length ? (
              <Select
                label='Modrinth release'
                placeholder='Choose a release to inspect'
                searchable
                disabled={pending}
                value={version || null}
                onChange={(v) => select(v || '')}
                data={versions.map((v) => ({
                  value: v.id,
                  label: [
                    v.name,
                    v.channel,
                    v.games.slice(0, 2).join(', '),
                    v.loaders.join(', '),
                    date(v.published),
                    v.id === installed?.modrinth?.version ? 'Installed' : '',
                  ]
                    .filter(Boolean)
                    .join(' · '),
                }))}
              />
            ) : (
              <Text>No matching primary .mrpack files up to 64 MiB.</Text>
            )}
            {preview.isFetching ? (
              <Loader size='sm' />
            ) : preview.error ? (
              <Fail error={preview.error} retry={preview.refetch} />
            ) : (
              preview.data && (
                <ReviewArchive
                  key={version + preview.data.file}
                  data={preview.data}
                  installed={installed}
                  base={url}
                  folders={props.folders}
                  done={props.done}
                />
              )
            )}
          </>
        )}
      </Stack>
    </Modal>
  );
}
export function ModrinthUpdates(props: Props) {
  const [selected, open] = useState<string | null>(null);
  const source = props.installed!.modrinth!;
  const result = useVersions(props.url, source.project);
  const game = gameVersion(props.installed?.tags),
    kind = loader(props.installed?.tags)?.toLowerCase();
  const next = result.data?.versions.find(
    (v) =>
      game &&
      kind &&
      v.id !== source.version &&
      v.channel === 'release' &&
      Date.parse(v.published) > Date.parse(source.published) &&
      v.games.includes(game) &&
      v.loaders.includes(kind),
  );
  return (
    <>
      {result.error && <Fail error={result.error} retry={result.refetch} />}
      <Group>
        {next ? (
          <Button onClick={() => open(next.id)}>Review update · {next.name}</Button>
        ) : (
          result.data && <Text size='sm'>No newer stable Modrinth release matches this game and loader.</Text>
        )}
        <Button variant='default' loading={result.isFetching} onClick={() => result.refetch()}>
          Check for updates
        </Button>
        <Button onClick={() => open('')}>All versions</Button>
      </Group>
      {selected !== null && (
        <Releases {...props} project={source.project} initial={selected} close={() => open(null)} />
      )}
    </>
  );
}
export function Modrinth(props: Props & { saved: string[]; toggle: (id: string) => void; onlySaved: boolean }) {
  const [project, open] = useState('');
  const [query, set] = useState({ q: '', loader: '', game: '', sort: 'relevance', page: 0 });
  const [term, type] = useState(''),
    [game, change] = useState('');
  const { saved, onlySaved } = props;
  const results = useQuery({
    queryKey: onlySaved ? [props.url, 'mr-saved', saved] : [props.url, 'modrinth', query],
    queryFn: async ({ signal }) => {
      const endpoint = props.url + '/modrinth';
      type Page = { hits: Hit[]; total: number };
      if (!onlySaved)
        return get<Page>(
          endpoint,
          { ...query, loader: query.loader || undefined, game: query.game || undefined },
          signal,
        );
      const hits: Hit[] = [];
      for (let i = 0; i < saved.length; i += 50)
        hits.push(...(await get<Page>(endpoint, { saved: saved.slice(i, i + 50).join(',') }, signal)).hits);
      return { hits, total: hits.length };
    },
    retry: false,
    staleTime: 60000,
  });
  const rows =
    results.data?.hits.filter((p) => !onlySaved || p.name.toLowerCase().includes(term.trim().toLowerCase())) || [];
  return (
    <>
      {onlySaved ? (
        <TextInput
          aria-label='Search saved Modrinth packs'
          placeholder='Search saved Modrinth packs'
          value={term}
          onChange={(e) => type(e.currentTarget.value)}
        />
      ) : (
        <form
          className='cf-line cf-wrap'
          onSubmit={(e) => {
            e.preventDefault();
            set({ ...query, q: term.trim(), game: game.trim(), page: 0 });
          }}
        >
          <TextInput
            aria-label='Search Modrinth'
            className='cf-grow'
            style={{ minWidth: 170 }}
            maxLength={100}
            leftSection={<IconSearch size={16} />}
            placeholder='Search Modrinth server packs'
            value={term}
            onChange={(e) => type(e.currentTarget.value)}
          />
          <TextInput
            aria-label='Minecraft version'
            placeholder='Minecraft 1.21.1'
            style={{ width: 144 }}
            pattern='[0-9.]+'
            maxLength={24}
            value={game}
            onChange={(e) => change(e.currentTarget.value)}
          />
          <Select
            aria-label='Loader'
            placeholder='All loaders'
            clearable
            w={145}
            data={loaders.map((label) => ({ label, value: label.toLowerCase() }))}
            value={query.loader || null}
            onChange={(v) => set({ ...query, page: 0, loader: v || '' })}
          />
          <Select
            aria-label='Order'
            w={160}
            allowDeselect={false}
            data={[
              { value: 'relevance', label: 'Relevance' },
              { value: 'downloads', label: 'Downloads' },
              { value: 'updated', label: 'Last updated' },
              { value: 'newest', label: 'Newest' },
            ]}
            value={query.sort}
            onChange={(v) => set({ ...query, page: 0, sort: v || 'relevance' })}
          />
          <Button type='submit'>Search</Button>
        </form>
      )}
      {results.isLoading && <Loader />}
      {results.error && <Fail error={results.error} retry={results.refetch} />}
      {results.data && (
        <>
          <Group justify='space-between'>
            <strong>{(onlySaved ? rows.length : results.data.total).toLocaleString()} Modrinth packs</strong>
            <Text size='sm'>Server support declared by authors · Inspect a release before installing</Text>
          </Group>
          {!rows.length && (
            <div className='cf-empty'>
              {onlySaved
                ? 'No bookmarks match. Save a pack from the Modrinth tab.'
                : 'No matching packs. Try another name or Minecraft version.'}
            </div>
          )}
          <div className='cf-grid'>
            {rows.map((p) => (
              <article className='cf-tile' key={p.id}>
                <button className='cf-open' aria-label={'View ' + p.name} onClick={() => open(p.id)}>
                  <div className='cf-cover'>
                    <Art src={p.image || p.logo} cls={'cf-landscape' + (!p.image ? ' cf-blur' : '')} />
                    <Art src={p.logo} cls='cf-logo' />
                    {props.installed?.modrinth?.project === p.id && (
                      <span className='cf-tags'>
                        <span>Installed</span>
                      </span>
                    )}
                  </div>
                  <div className='cf-copy'>
                    <strong>{p.name}</strong>
                    {p.author && <small>by {p.author}</small>}
                    <p>{p.description}</p>
                    <div className='cf-foot'>
                      <IconDownload size={14} />
                      {fmt.format(p.downloads)} · {date(p.updated)}
                      <span className='cf-right cf-action'>
                        Versions <IconChevronRight size={15} />
                      </span>
                    </div>
                  </div>
                </button>
                <Save pack={p} saved={saved.includes(p.id)} toggle={(hit) => props.toggle(hit.id)} />
              </article>
            ))}
          </div>
          {!onlySaved && (
            <Group justify='center'>
              <Button variant='default' disabled={!query.page} onClick={() => set({ ...query, page: query.page - 1 })}>
                Previous
              </Button>
              Page {query.page + 1}
              <Button
                variant='default'
                disabled={query.page >= 399 || (query.page + 1) * 12 >= results.data.total}
                onClick={() => set({ ...query, page: query.page + 1 })}
              >
                Next
              </Button>
            </Group>
          )}
        </>
      )}
      {project && (
        <Releases {...props} project={project} game={query.game} kind={query.loader} close={() => open('')} />
      )}
    </>
  );
}
