import { Alert, Button, Checkbox, FileButton, Group, Loader, Modal, Select, Stack, Text } from '@mantine/core';
import { useMutation, useQuery, useIsMutating } from '@tanstack/react-query';
import { useState } from 'react';
import { axiosInstance, httpErrorToHuman } from '@/api/axios.ts';
import getFileUploadUrl from '@/api/server/files/getFileUploadUrl.ts';
import { useServerStore } from '@/stores/server.ts';
import { Fail, Tags } from './Catalog';
import { get, size, runtimeMismatch, type Receipt } from './data';

export type Preview = Receipt & {
  excluded?: string[];
  count: number;
  bytes: number;
  skipped: number;
  required: string;
};
export function ImportPack({
  archives,
  done,
  folders,
  installed,
}: {
  installed: Receipt | null;
  archives: string[];
  done: () => void;
  folders: string[];
}) {
  const [opened, open] = useState(false),
    [name, choose] = useState('');
  const uuid = useServerStore((s) => s.server.uuid);
  const base = '/api/client/servers/' + uuid + '/extensions/in.brainafk.modpacks';
  const preview = useQuery({
    queryKey: [base, 'preview-mrpack', name],
    queryFn: () => get<Preview>(base + '/import', { name }),
    enabled: opened && !!name,
    retry: false,
    refetchOnWindowFocus: false,
  });
  function select(value: string | null) {
    choose(value || '');
  }
  const upload = useMutation({
    mutationFn: async (file: File) => {
      if (!file.name.endsWith('.mrpack') || file.size > 64 * 1024 * 1024)
        throw Error('Select a .mrpack archive up to 64 MiB.');
      const filename = 'import-' + crypto.randomUUID() + '.mrpack';
      const { url } = await getFileUploadUrl(uuid, '/');
      const form = new FormData();
      form.append('files', file, filename);
      await axiosInstance.post(url, form, { headers: { 'Content-Type': 'multipart/form-data' } });
      select(filename);
    },
  });
  const installing = useIsMutating({ mutationKey: [base, 'archive'] });
  const pending = upload.isPending || installing > 0;
  return (
    <>
      <Button variant='light' onClick={() => open(true)}>
        Import .mrpack
      </Button>
      <Modal
        opened={opened}
        onClose={() => {
          if (!pending) {
            open(false);
          }
        }}
        title='Import a Modrinth pack'
        size='lg'
        centered
      >
        <Stack className='cf'>
          <Text size='sm'>
            Upload a .mrpack file or select one already at the server root. The original archive stays in Files, even if
            you cancel.
          </Text>
          <Group>
            <FileButton
              accept='.mrpack'
              onChange={(file) => {
                if (file) {
                  select('');
                  upload.mutate(file);
                }
              }}
            >
              {(props) => (
                <Button {...props} disabled={pending} loading={upload.isPending}>
                  Upload archive
                </Button>
              )}
            </FileButton>
            <Select
              aria-label='Server archive'
              placeholder='Choose from Files'
              style={{ flex: 1, minWidth: 180 }}
              disabled={pending}
              value={name || null}
              data={[...new Set([...archives, ...(name ? [name] : [])])]}
              onChange={(v) => {
                upload.reset();
                select(v);
              }}
            />
          </Group>
          {upload.error && (
            <Alert color='red'>
              {'response' in upload.error ? httpErrorToHuman(upload.error) : upload.error.message}
            </Alert>
          )}
          {preview.isFetching ? (
            <Loader size='sm' />
          ) : preview.error ? (
            <Fail error={preview.error} retry={preview.refetch} />
          ) : (
            preview.data && (
              <ReviewArchive
                key={preview.data.file}
                data={preview.data}
                installed={installed}
                folders={folders}
                done={done}
                base={base}
                name={name}
              />
            )
          )}
        </Stack>
      </Modal>
    </>
  );
}

export function ReviewArchive({
  installed,
  data,
  folders,
  done,
  base,
  name,
}: {
  installed: Receipt | null;
  data: Preview;
  folders: string[];
  done: () => void;
  base: string;
  name?: string;
}) {
  const [trusted, confirm] = useState(false);
  const egg = useServerStore((s) => s.server.egg.name);
  const offline = useServerStore((s) => s.state) === 'offline';
  const install = useMutation({
    mutationKey: [base, 'archive'],
    mutationFn: () =>
      axiosInstance.post(
        base,
        data.modrinth
          ? { action: 'modrinth', project: data.modrinth.project, version: data.modrinth.version, hash: data.file }
          : { action: 'import', name, hash: data.file },
      ),
    onSuccess: done,
  });
  const pending = install.isPending;
  return (
    <>
      <strong>{data.version}</strong>
      <Tags tags={data.tags} />
      <Text size='sm'>
        Loader {data.required} · {data.count} server JARs · {size(data.bytes)} staged · {data.skipped} entries skipped
      </Text>
      {runtimeMismatch(egg, installed, data.tags, data.required) && (
        <Alert color='orange' title='Runtime change detected'>
          The game or loader differs from the installed pack or server egg. Check Runtime before starting. A pack
          restore will not undo changes Minecraft makes to your world.
        </Alert>
      )}
      {data.excluded?.length ? (
        <Alert color='orange' title='Client-only mods excluded'>
          Modrinth marks these files as unsupported on a dedicated server, despite the pack manifest.
          <ul>
            {data.excluded.map((path) => (
              <li key={path}>{path}</li>
            ))}
          </ul>
        </Alert>
      ) : null}
      <Text size='sm'>
        Server overrides take priority. Client-only, optional and unmanaged files are skipped. Only Modrinth CDN
        dependencies with SHA-512 checksums are supported. Configure Java and the loader separately before starting.
      </Text>
      <Text size='sm'>
        This replaces the folders below and retains the prior set. Make a world backup and pause scheduled starts.
      </Text>
      <div className='cf-tags'>
        {folders.map((n) => (
          <span key={n}>{n}</span>
        ))}
      </div>
      <Checkbox
        label='I trust the archive and have checked disk space and backups.'
        checked={trusted}
        onChange={(e) => confirm(e.currentTarget.checked)}
      />
      {!offline && <Alert color='orange'>Stop the server before importing.</Alert>}
      {install.error && <Alert color='red'>{httpErrorToHuman(install.error)}</Alert>}
      <Button disabled={!offline || !trusted || pending} onClick={() => install.mutate()}>
        {data.modrinth ? 'Install Modrinth release' : 'Import server files'}
      </Button>
    </>
  );
}
