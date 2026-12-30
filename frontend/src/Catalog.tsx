import { Alert, Button, Group, Select, Skeleton, TextInput } from '@mantine/core';
import { useDebouncedValue } from '@mantine/hooks';
import {
  IconBookmark,
  IconBookmarkFilled,
  IconChevronLeft,
  IconChevronRight,
  IconDownload,
  IconExternalLink,
  IconLayoutGrid,
  IconList,
  IconSearch,
  IconX,
  IconCube,
  IconCheck,
  IconAdjustmentsHorizontal,
} from '@tabler/icons-react';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { httpErrorToHuman } from '@/api/axios.ts';
import { safeLocalStorageGet, safeLocalStorageSet } from '@/lib/safeStorage.ts';
import { type Pack, title, fmt, get, sortBy, loader, gameVersion, categories, date, project } from './data';
export function Art({ src, cls, alt = '' }: { src?: string; cls: string; alt?: string }) {
  const [bad, setBad] = useState('');
  return (src?.startsWith('https://media.forgecdn.net/') ||
    src?.startsWith('https://cdn.modrinth.com/') ||
    src?.startsWith('https://cdn-raw.modrinth.com/')) &&
    src !== bad ? (
    <img className={cls} alt={alt} src={src} loading='lazy' referrerPolicy='no-referrer' onError={() => setBad(src)} />
  ) : (
    <span className={cls + ' cf-placeholder'}>
      <IconCube size={30} />
    </span>
  );
}
export function Save<T extends { name: string }>({
  pack,
  saved,
  toggle,
}: {
  pack: T;
  saved: boolean;
  toggle: (p: T) => void;
}) {
  const Icon = saved ? IconBookmarkFilled : IconBookmark;
  return (
    <button
      type='button'
      className='cf-icon cf-save'
      aria-label={(saved ? 'Unsave ' : 'Save ') + pack.name}
      aria-pressed={saved}
      title={saved ? 'Remove from saved' : 'Save pack'}
      onClick={() => toggle(pack)}
    >
      <Icon size={19} />
    </button>
  );
}
export function Tags({ tags }: { tags?: string[] | null }) {
  return (
    <span className='cf-tags'>
      {[gameVersion(tags), loader(tags)].filter(Boolean).map((t) => (
        <span key={t}>{t}</span>
      ))}
    </span>
  );
}
export function Fail({ error, retry }: { error: unknown; retry: () => void }) {
  return (
    <Alert color='red' role='alert'>
      {httpErrorToHuman(error)}{' '}
      <Button variant='subtle' size='xs' onClick={() => retry()}>
        Try again
      </Button>
    </Alert>
  );
}
type Props = {
  url: string;
  saved: number[];
  onlySaved: boolean;
  toggle: (p: Pack) => void;
  open: (p: Pack) => void;
  current?: number;
};
export function Catalog({ url, saved, onlySaved, toggle, open, current }: Props) {
  const [search, write] = useState(''),
    [term] = useDebouncedValue(search.trim(), 420);
  const [page, go] = useState(0),
    [slide, show] = useState(0);
  const [list, layout] = useState(safeLocalStorageGet('cf.layout') === 'list');
  const [filters, set] = useState<Record<string, string>>({ sort: safeLocalStorageGet('cf.sort') || '2' });
  const [expanded, expand] = useState(false);
  const params = { ...filters, page, q: term };
  const results = useQuery({
    queryKey: onlySaved ? [url, 'saved', saved] : [url, 'browse', params],
    queryFn: async ({ signal }) => {
      if (!onlySaved) return get<Pack[]>(url + '/catalog', params, signal);
      const cards: Pack[] = [];
      for (let i = 0; i < saved.length; i += 50)
        cards.push(...(await get<Pack[]>(url + '/catalog', { saved: saved.slice(i, i + 50).join(',') }, signal)));
      return cards;
    },
    enabled: onlySaved || term === search.trim(),
    retry: false,
    gcTime: 0,
  });
  const rows = (results.data || []).filter(
    (m) => !onlySaved || [m.name, m.summary, m.author].join(' ').toLowerCase().includes(term.toLowerCase()),
  );
  const fresh = !onlySaved && !term && !page && Object.keys(filters).length === 1 && filters.sort === '2';
  const highlights = rows.filter((p) => p.images[0]?.url).slice(0, 5);
  const hero = fresh ? highlights[slide % highlights.length] : undefined;
  const reset = () => {
    write('');
    set({ sort: '2' });
    go(0);
    show(0);
  };
  const field = (name: string, label: string, items: Record<string, string>, searchable = false) => (
    <Select
      aria-label={label}
      placeholder={label}
      searchable={searchable}
      clearable={name !== 'sort'}
      allowDeselect={name !== 'sort'}
      data={Object.entries(items).map(([value, label]) => ({ value, label }))}
      value={filters[name] || null}
      onChange={(v) => {
        const next = { ...filters };
        if (v) next[name] = v;
        else delete next[name];
        set(next);
        go(0);
        show(0);
      }}
    />
  );
  const save = (p: Pack) => <Save pack={p} saved={saved.includes(p.id)} toggle={toggle} />;
  return (
    <>
      {hero && (
        <section className='cf-feature' aria-label='Popular packs'>
          <Art src={hero.images[0].url} cls='cf-scene' />
          <div className='cf-story'>
            <div className='cf-caption'>
              <Art cls='cf-mark' src={hero.logo} />
              <span>{hero.author}</span>
              <span>·</span>
              <IconDownload size={15} />
              {fmt.format(hero.downloads)}
            </div>
            <h2>{title(hero)}</h2>
            <p>{hero.summary}</p>
            <div className='cf-tools'>
              <button className='cf-primary' onClick={() => open(hero)}>
                Explore pack <IconChevronRight size={17} />
              </button>
              {save(hero)}
              <a
                className='cf-icon'
                href={project(hero)}
                target='_blank'
                rel='noreferrer'
                aria-label='Open on CurseForge'
                title='Open on CurseForge'
              >
                <IconExternalLink size={18} />
              </a>
            </div>
          </div>
          <div className='cf-carousel'>
            {highlights.map((p, i) => (
              <button key={p.id} aria-label={'Show ' + p.name} aria-pressed={p.id === hero.id} onClick={() => show(i)}>
                <Art cls='cf-mark' src={p.logo} />
              </button>
            ))}
          </div>
        </section>
      )}
      <div className='cf-bar'>
        <TextInput
          className='cf-search'
          aria-label='Search packs'
          placeholder={onlySaved ? 'Search saved packs' : 'Search CurseForge modpacks…'}
          maxLength={120}
          value={search}
          onChange={(e) => {
            write(e.currentTarget.value);
            go(0);
            show(0);
          }}
          leftSection={<IconSearch size={18} />}
          rightSection={
            search ? (
              <button
                className='cf-icon'
                aria-label='Clear search'
                onClick={() => {
                  write('');
                  go(0);
                }}
              >
                <IconX size={15} />
              </button>
            ) : null
          }
        />
        {!onlySaved && (
          <>
            <button
              className='cf-icon cf-mobile'
              aria-label='Toggle filters'
              aria-expanded={expanded}
              onClick={() => expand(!expanded)}
            >
              <IconAdjustmentsHorizontal size={19} />
            </button>
            <div className='cf-filters' data-open={expanded}>
              {field(
                'game',
                'Minecraft',
                Object.fromEntries(
                  [
                    '26.3',
                    '26.2',
                    '26.1.2',
                    '26.1',
                    '1.21.11',
                    '1.21.10',
                    '1.21.8',
                    '1.21.5',
                    '1.21.4',
                    '1.21.1',
                    '1.21',
                    '1.20.6',
                    '1.20.4',
                    '1.20.2',
                    '1.20.1',
                    '1.20',
                    '1.19.4',
                    '1.19.2',
                    '1.18.2',
                    '1.17.1',
                    '1.16.5',
                    '1.15.2',
                    '1.14.4',
                    '1.12.2',
                    '1.10.2',
                    '1.7.10',
                  ].map((v) => [v, v]),
                ),
                true,
              )}
              {field('loader', 'Loader', { 1: 'Forge', 4: 'Fabric', 5: 'Quilt', 6: 'NeoForge' })}
              {field('category', 'Category', categories, true)}
            </div>
          </>
        )}
      </div>
      <div className='cf-line cf-heading'>
        <h3>{onlySaved ? 'Saved packs' : term ? 'Search results' : 'Browse packs'}</h3>
        {!onlySaved && (Object.keys(filters).length > 1 || term) && (
          <button className='cf-link' onClick={reset}>
            Clear filters
          </button>
        )}
        <div className='cf-tools cf-right'>
          {!onlySaved && field('sort', 'Sort', sortBy)}
          {[IconLayoutGrid, IconList].map((Icon, i) => (
            <button
              key={i}
              aria-label={i ? 'List view' : 'Grid view'}
              aria-pressed={list === !!i}
              className='cf-icon'
              onClick={() => {
                layout(!!i);
                safeLocalStorageSet('cf.layout', i ? 'list' : 'grid');
              }}
            >
              <Icon size={19} />
            </button>
          ))}
        </div>
      </div>
      {results.error ? (
        <Fail error={results.error} retry={results.refetch} />
      ) : results.isPending ? (
        <div className='cf-grid'>
          {Array.from({ length: 6 }, (_, i) => (
            <Skeleton key={i} height={220} radius='md' />
          ))}
        </div>
      ) : !rows.length ? (
        <div className='cf-empty'>
          <IconBookmark size={32} />
          <h3>{onlySaved && !term ? 'Save packs for later' : 'No matching packs'}</h3>
          {onlySaved && !term
            ? 'Use the bookmark on a pack to keep it in this browser.'
            : 'Try another name or remove a filter.'}
        </div>
      ) : (
        <div className={'cf-grid' + (list ? ' cf-list' : '')}>
          {rows.map((p) => (
            <article className='cf-tile' key={p.id}>
              <button className='cf-open' onClick={() => open(p)} aria-label={'View ' + p.name}>
                <div className='cf-cover'>
                  <Art src={p.images[0]?.preview || p.logo} cls={'cf-landscape' + (!p.images[0] ? ' cf-blur' : '')} />
                  <Art src={p.logo} cls='cf-logo' />
                  <Tags tags={p.tags} />
                </div>
                <div className='cf-copy'>
                  <div className='cf-line'>
                    <strong title={p.name}>{p.name}</strong>
                    {p.id === current && <IconCheck color='#74dbbd' size={18} />}
                  </div>
                  <small>
                    by {p.author} {p.genres[0] && ' · ' + p.genres[0]}
                  </small>
                  <p>{p.summary}</p>
                  <div className='cf-foot'>
                    <IconDownload size={14} />
                    {fmt.format(p.downloads)}
                    <span>·</span>
                    {date(p.updated)}
                    <span className='cf-right cf-action'>
                      Versions <IconChevronRight size={15} />
                    </span>
                  </div>
                </div>
              </button>
              {save(p)}
            </article>
          ))}
        </div>
      )}
      {!onlySaved && !results.isPending && (
        <Group justify='center' mt='lg'>
          <Button
            variant='default'
            disabled={!page}
            onClick={() => go(page - 1)}
            leftSection={<IconChevronLeft size={15} />}
          >
            Previous
          </Button>
          Page {page + 1}
          <Button
            variant='default'
            disabled={rows.length < 12 || page === 399}
            onClick={() => go(page + 1)}
            rightSection={<IconChevronRight size={15} />}
          >
            Next
          </Button>
        </Group>
      )}
    </>
  );
}
