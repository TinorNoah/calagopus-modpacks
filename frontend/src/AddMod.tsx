import { Alert, Button, Group, Loader, Modal, Select, Stack, Text, TextInput } from '@mantine/core';
import { useDebouncedValue } from '@mantine/hooks';
import { IconPlus, IconSearch } from '@tabler/icons-react';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Art, Fail } from './Catalog';
import { gameVersion, loader, loaders, get, size, channel, type Receipt, type Pack } from './data';
import { ModChanges } from './ModChanges';
import { ProviderSwitch, useSource } from './Provider';

type Mod = Omit<Pack, 'id'> & { id: number | string };
type FileRow = { id: number | string; name: string; bytes: number; dependencies: number; channel: number };
type Props = { base: string; installed: Receipt | null; done: () => void; offline: boolean; enabled: boolean };

export function AddMod(props: Props) {
  const { name } = useSource();
  const [opened, open] = useState(false);
  return (
    <>
      <Button leftSection={<IconPlus size={18} />} onClick={() => open(true)}>
        Install a mod
      </Button>
      <Modal opened={opened} onClose={() => open(false)} title={'Install a mod · ' + name} size='xl'>
        {opened &&
          (props.enabled ? (
            <Installer
              {...props}
              done={() => {
                open(false);
                props.done();
              }}
            />
          ) : (
            <Alert>
              Individual mod installs are disabled. Ask a panel administrator to enable a catalog and individual mods in
              Configure.
            </Alert>
          ))}
      </Modal>
    </>
  );
}

function Installer({ base, installed, done, offline }: Props) {
  const { modrinth, name, url } = useSource();
  const [version, setVersion] = useState('');
  const [choice, setChoice] = useState<string | null>(null);
  const [search, write] = useState('');
  const [term] = useDebouncedValue(search.trim(), 400);
  const [page, setPage] = useState(0);
  const [pack, select] = useState<Mod | null>(null);
  const [file, pick] = useState<FileRow | null>(null);
  const game = installed ? gameVersion(installed.tags) || '' : version.trim();
  const kind = installed ? loader(installed.tags) || '' : choice || '';
  const type = ({ Forge: 1, Fabric: 4, Quilt: 5, NeoForge: 6 } as Record<string, number>)[kind];
  const ready = !!type && /^\d{1,3}\.\d{1,3}(\.\d{1,3})?$/.test(game);
  const params = { mods: true, game, loader: modrinth ? kind.toLowerCase() : type };
  const projects = useQuery({
    queryKey: [base, url, 'mods', params, term, page],
    queryFn: ({ signal }) =>
      modrinth
        ? get<{ hits: (Mod & { description: string })[] }>(base + url, { ...params, q: term, page }, signal).then((r) =>
            r.hits.map((m) => ({ ...m, summary: m.description })),
          )
        : get<Mod[]>(base + url, { ...params, q: term, page }, signal),
    enabled: ready && !pack && term === search.trim(),
    retry: false,
    gcTime: 0,
  });
  const files = useQuery({
    queryKey: [base, url, 'modFiles', params, pack?.id],
    queryFn: () => get<FileRow[]>(base + url, { ...params, project: pack?.id }),
    enabled: !!pack,
    retry: false,
    gcTime: 0,
  });
  if (installed && !ready)
    return (
      <Alert>
        This installation has no supported Minecraft version and loader combination. Check its release details.
      </Alert>
    );
  return (
    <Stack className='cf cf-install'>
      <ProviderSwitch
        reset={() => {
          pick(null);
          select(null);
          setPage(0);
        }}
        locked={!!file}
      />
      <ol className='cf-steps'>
        {['Find a mod', 'Choose version', 'Review'].map((title, i) => (
          <li key={title} aria-current={i === (file ? 2 : pack ? 1 : 0) ? 'step' : undefined}>
            <span>{i + 1}</span>
            {title}
          </li>
        ))}
      </ol>
      {installed || pack ? (
        <Text size='sm'>
          Minecraft {game} · {kind}
        </Text>
      ) : (
        <>
          <Text size='sm'>
            Choose the version and loader already running on this server. Installing a mod saves these settings without
            changing the loader.
          </Text>
          <Group grow align='start'>
            <TextInput
              label='Minecraft version'
              placeholder='e.g. 1.21.1'
              value={version}
              onChange={(e) => {
                setVersion(e.currentTarget.value);
                setPage(0);
              }}
            />
            <Select
              label='Mod loader'
              placeholder='Choose loader'
              data={loaders}
              value={choice}
              onChange={(v) => {
                setChoice(v);
                setPage(0);
              }}
            />
          </Group>
          {kind && game && !ready && (
            <Text c='orange' size='sm'>
              Enter a release number such as 1.21.1.
            </Text>
          )}
        </>
      )}
      {!offline && <Alert>You can browse now. Stop the server before installing.</Alert>}
      {!pack ? (
        <>
          <TextInput
            autoFocus={!!installed}
            disabled={!ready}
            leftSection={<IconSearch size={17} />}
            placeholder={'Search ' + name + ' mods'}
            aria-label={'Search ' + name + ' mods'}
            value={search}
            maxLength={120}
            onChange={(e) => {
              write(e.currentTarget.value);
              setPage(0);
            }}
          />
          {ready &&
            (projects.isLoading || term !== search.trim() ? (
              <Loader />
            ) : projects.error ? (
              <Fail error={projects.error} retry={projects.refetch} />
            ) : (
              <>
                <div>
                  {projects.data?.map((m) => (
                    <div className='cf-row cf-mod-result' key={m.id}>
                      <Art cls='cf-mark' src={m.logo} />
                      <div className='cf-grow'>
                        <strong>{m.name}</strong>
                        <small>by {m.author}</small>
                        <p>{m.summary}</p>
                      </div>
                      <Button size='xs' variant='light' onClick={() => select(m)}>
                        Choose version
                      </Button>
                    </div>
                  ))}
                </div>
                {!projects.data?.length && <p>No matching mods on this page.</p>}
                <Group justify='space-between'>
                  <Button variant='default' disabled={!page} onClick={() => setPage(page - 1)}>
                    Previous
                  </Button>
                  Page {page + 1}
                  <Button
                    variant='default'
                    disabled={projects.data?.length !== 12 || page >= 399}
                    onClick={() => setPage(page + 1)}
                  >
                    Next
                  </Button>
                </Group>
              </>
            ))}
        </>
      ) : (
        <>
          <Group>
            <Button size='xs' variant='default' onClick={() => (file ? pick(null) : select(null))}>
              Back
            </Button>
            <Art cls='cf-mark' src={pack.logo} />
            <a
              className='cf-link'
              href={
                (modrinth ? 'https://modrinth.com/mod/' : 'https://www.curseforge.com/minecraft/mc-mods/') +
                encodeURIComponent(pack.slug)
              }
              target='_blank'
              rel='noreferrer'
            >
              {pack.name} ↗
            </a>
          </Group>
          {file ? (
            <>
              <strong>{file.name}</strong>
              <Text size='sm'>
                {channel(file.channel)} · {size(file.bytes)} · {file.dependencies} required dependencies listed
              </Text>
              <ModChanges
                base={base}
                ids={[file.id]}
                profile={installed ? undefined : [game, kind]}
                installing
                offline={offline}
                done={done}
              />
            </>
          ) : files.isLoading ? (
            <Loader />
          ) : files.error ? (
            <Fail error={files.error} retry={files.refetch} />
          ) : (
            <>
              {files.data?.map((v) => (
                <div key={v.id} className='cf-row'>
                  <div className='cf-grow'>
                    <strong>{v.name}</strong>
                    <small>
                      {channel(v.channel)} · {size(v.bytes)}
                    </small>
                  </div>
                  <Button size='xs' onClick={() => pick(v)}>
                    Review install
                  </Button>
                </div>
              ))}
              {!files.data?.length && <Text>No eligible JARs for this version and loader.</Text>}
            </>
          )}
        </>
      )}
    </Stack>
  );
}
