import { Alert, Button, Checkbox, Group, Modal, NativeSelect, Select, Stack, Text, TextInput } from '@mantine/core';
import { IconLink } from '@tabler/icons-react';
import { useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { axiosInstance, httpErrorToHuman } from '@/api/axios.ts';
import { gameVersion, loader, type Receipt } from './data';
import type { Inventory } from './sources';

type Project = { id: number | string; name: string; author: string; slug: string };
export type ProjectLink = { old: Project; new: Project; game: string; loader: string };

function provider(id: Project['id']) {
  return typeof id === 'number' ? 'CurseForge' : 'Modrinth';
}

function projectId(source: string, value: string) {
  if (source === 'Modrinth') return /^[a-zA-Z0-9]{1,32}$/.test(value) ? value : null;
  return /^[1-9]\d{0,9}$/.test(value) && Number(value) <= 4294967295 ? Number(value) : null;
}

function Pair({ link }: { link: ProjectLink }) {
  return <div className='cf-project-pair'>
    {[link.old, link.new].map((project, i) => (
      <div key={i}>
        <small>{i ? 'Replacement' : 'Original'} · {provider(project.id)} #{project.id}</small>
        <a href={(typeof project.id === 'number' ? 'https://www.curseforge.com/minecraft/mc-mods/' : 'https://modrinth.com/mod/') + encodeURIComponent(project.slug)}
          target='_blank' rel='noopener noreferrer'>{project.name} ↗</a>
        <small>by {project.author}</small>
      </div>
    ))}
  </div>;
}

export function ProjectLinks({ base, links, installed, inventory, error, controls }: {
  base: string;
  links: ProjectLink[];
  installed: Receipt | null;
  inventory?: Inventory;
  error?: string;
  controls: { curseforge: boolean; modrinth: boolean; addons: boolean };
}) {
  const query = useQueryClient();
  const [opened, open] = useState(false);
  const providers = [...(controls.curseforge ? ['CurseForge'] : []), ...(controls.modrinth ? ['Modrinth'] : [])];
  const [from, setFrom] = useState(providers[0]);
  const [to, setTo] = useState(providers[0]);
  const [oldId, old] = useState('');
  const [newId, replacement] = useState('');
  const [preview, show] = useState<ProjectLink | null>(null);
  const [removing, remove] = useState<ProjectLink | null>(null);
  const [trusted, trust] = useState(false);
  const [busy, wait] = useState(false);
  const [failure, fail] = useState('');
  const [notice, notify] = useState('');
  const suggested = error?.match(/project move (\d+) → (\d+)/i);
  const game = gameVersion(installed?.tags);
  const kind = loader(installed?.tags);
  const choices = new Map<string, string>();
  for (const [name, match] of Object.entries(inventory?.files || {})) {
    const id = from === 'Modrinth' ? match.mrId : match.cfId;
    if (id) choices.set(String(id), name);
  }
  function reset() {
    show(null); remove(null); trust(false); fail(''); notify('');
  }
  async function submit(action: 'preview' | 'save' | 'remove') {
    wait(true); fail(''); notify('');
    try {
      const body = action === 'preview' ? { action, old: origin, new: target } :
        { action, link: action === 'save' ? preview : removing };
      const { data } = await axiosInstance.post(base + '/links', body);
      if (action === 'preview') show(data);
      else {
        await query.invalidateQueries({ queryKey: [base], exact: true });
        await query.invalidateQueries({ queryKey: [base, 'mod-scan'] });
        reset(); old(''); replacement('');
        notify(action === 'save' ? 'Link saved. Check mod updates to review the replacement.' : 'Link removed. Installed files are unchanged.');
      }
    } catch (e) { fail(httpErrorToHuman(e)); }
    finally { wait(false); }
  }
  const origin = projectId(from, oldId);
  const target = projectId(to, newId);
  const valid = origin !== null && target !== null;
  return <>
    <Button leftSection={<IconLink size={16} />} variant='default' onClick={() => {
      reset(); setFrom(providers[0]); setTo(providers[0]); old(suggested?.[1] || ''); replacement(suggested?.[2] || ''); open(true);
    }}>{error ? 'Link these projects' : 'Project links' + (links.length ? ' (' + links.length + ')' : '')}</Button>
    <Modal opened={opened} onClose={() => !busy && open(false)} title='Project links' size='lg'>
      <Stack className='cf' gap='sm'>
        {failure && <Alert role='alert' color='red'>{failure}</Alert>}
        {notice && <Alert role='status' color='teal'>{notice}</Alert>}
        {preview || removing ? <>
          <Pair link={(preview || removing)!} />
          {preview ? <>
            <Alert color='orange'>Updates on this server will use the replacement for Minecraft {preview.game} · {preview.loader}.
              Dependencies that require the original can use the replacement. Saving changes no files.</Alert>
            <Checkbox label='I verified these projects are the same mod and trust the replacement.'
              checked={trusted} onChange={(e) => trust(e.currentTarget.checked)} />
          </> : <Text>Remove this link for {removing?.game} · {removing?.loader}? Installed files will stay in place.</Text>}
          <Group justify='space-between'>
            <Button variant='default' disabled={busy} onClick={reset}>Back</Button>
            {preview ? <Button loading={busy} disabled={!trusted} onClick={() => submit('save')}>Save link</Button> :
              <Button color='red' loading={busy} onClick={() => submit('remove')}>Remove link</Button>}
          </Group>
        </> : <>
          {controls.addons && providers.length > 0 && game && kind && <>
            <Text size='sm'>Choose where to get future updates for Minecraft {game} · {kind}. Copy project IDs from the mod pages. Modrinth IDs are case-sensitive.</Text>
            <div className='cf-project-pair'>
              <NativeSelect label='Original provider' data={providers} value={from} disabled={busy}
                onChange={(e) => { setFrom(e.currentTarget.value); old(''); }} />
              <NativeSelect label='Replacement provider' data={providers} value={to} disabled={busy}
                onChange={(e) => { setTo(e.currentTarget.value); replacement(''); }} />
            </div>
            {choices.size > 0 && <Select searchable clearable label='Choose an installed mod (optional)'
              placeholder='Search by JAR name' disabled={busy}
              value={choices.has(oldId) ? oldId : null}
              data={[...choices].map(([value, label]) => ({ value, label }))}
              onChange={(v) => old(v || '')} />}
            <div className='cf-project-pair'>
              <TextInput label='Original project ID' inputMode={from === 'CurseForge' ? 'numeric' : 'text'} autoCapitalize='none' value={oldId} disabled={busy}
                onChange={(e) => old(e.currentTarget.value.trim())} />
              <TextInput label='Replacement project ID' inputMode={to === 'CurseForge' ? 'numeric' : 'text'} autoCapitalize='none' value={newId} disabled={busy}
                onChange={(e) => replacement(e.currentTarget.value.trim())} />
            </div>
            {valid && origin === target && <Alert color='orange'>Choose two different projects.</Alert>}
            <Button disabled={!valid || origin === target} loading={busy} onClick={() => submit('preview')}>Preview link</Button>
          </>}
          <strong>Saved links ({links.length})</strong>
          {!links.length && <Text size='sm' c='dimmed'>Automatic detection runs when no link is saved.</Text>}
          {links.map((link) => <div key={link.game + link.loader + provider(link.old.id) + link.old.id}>
            <Pair link={link} />
            <Group justify='space-between'>
              <small>{link.game} · {link.loader}{game !== link.game || kind !== link.loader || !controls.addons || ![link.old, link.new].every(p => providers.includes(provider(p.id))) ? ' · Inactive' : ''}</small>
              <Button color='red' size='compact-sm' variant='subtle' disabled={busy}
                onClick={() => { reset(); remove(link); }}>Unlink</Button>
            </Group>
          </div>)}
        </>}
      </Stack>
    </Modal>
  </>;
}
