import { Alert, Button, Group, Loader, Modal, Stack, Text } from '@mantine/core';
import { useMutation, useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Link } from 'react-router';
import { axiosInstance, httpErrorToHuman } from '@/api/axios.ts';
import getServer from '@/api/server/getServer.ts';
import getVariables from '@/api/server/startup/getVariables.ts';
import updateDockerImage from '@/api/server/startup/updateDockerImage.ts';
import updateVariables from '@/api/server/startup/updateVariables.ts';
import { useServerStore } from '@/stores/server.ts';
import { Fail } from './Catalog';
import { get, type Receipt } from './data';
import { javaImage } from './java';

type Plan = {
  kind?: 'Forge' | 'NeoForge' | 'Quilt' | 'Fabric';
  java: number;
  pinned: boolean;
  game: string;
  loader?: string;
  installer?: string;
  file: number | string;
};
export function Runtime({ installed, done }: { installed: Receipt | null; done: () => void }) {
  const server = useServerStore((s) => s.server);
  const update = useServerStore((s) => s.updateServer);
  const offline = useServerStore((s) => s.state) === 'offline';
  const uuid = server.uuid;
  const url = '/api/client/servers/' + uuid + '/extensions/in.brainafk.modpacks';
  const setup = useQuery({
    queryKey: [url, 'runtime', installed?.project, installed?.file],
    queryFn: () => get<Plan>(url + '/runtime'),
    enabled: !!installed,
    retry: false,
  });
  const vars = useQuery({
    queryKey: [url, 'startupJar'],
    queryFn: async () => (await getVariables(uuid)).find((v) => v.envVariable === 'SERVER_JARFILE') ?? null,
    retry: false,
  });
  const plan = setup.data;
  const [review, setReview] = useState(false);
  const [undo, setUndo] = useState<{ previous: string; selected: string } | null>(null);
  const [progress, step] = useState('');
  const [queued, queue] = useState(false);
  const image = plan && javaImage(server.egg.dockerImages, server.image, plan.java);
  const compatible = !!image && server.image === image;
  const jar = vars.data;
  const native = plan?.loader && plan.kind && plan.kind !== 'Fabric' ? plan.kind : undefined;
  const egg = server.egg.name.toLowerCase();
  const matches =
    native === 'Quilt'
      ? egg === 'quilt' && jar?.value === 'server.jar' && server.startup.includes('SERVER_JARFILE')
      : server.startup.includes('@unix_args.txt') &&
        (native === 'Forge' ? ['forge', 'forge minecraft'].includes(egg) : egg === 'neoforge');
  const fabric =
    plan?.kind === 'Fabric' &&
    !!plan.loader &&
    egg.includes('fabric') &&
    jar?.isEditable &&
    !jar.isSecret &&
    server.startup.includes('SERVER_JARFILE');
  const supported = native ? matches : fabric;
  async function preflight(expectedImage: string, expectedJar?: string) {
    const [fresh, resources, variables] = await Promise.all([
      getServer(uuid),
      get<{ resources: { state: string } }>('/api/client/servers/' + uuid + '/resources'),
      expectedJar === undefined ? undefined : getVariables(uuid),
    ]);
    const current = variables?.find((v) => v.envVariable === 'SERVER_JARFILE');
    if (
      resources.resources.state !== 'offline' ||
      fresh.status ||
      fresh.startup !== server.startup ||
      fresh.egg.name !== server.egg.name ||
      fresh.image !== expectedImage ||
      (expectedJar !== undefined &&
        (current?.value !== expectedJar || current.isSecret || (fabric && !current.isEditable)))
    )
      throw Error('Power or startup settings changed. Refresh the page and review the runtime.');
    return fresh;
  }
  async function selectJar(value: string) {
    await updateVariables(uuid, [{ envVariable: 'SERVER_JARFILE', value }]);
    const next = await vars.refetch();
    if (next.error || next.data?.value !== value) throw Error('Could not confirm the selected JAR. Check Startup.');
  }
  const action = useMutation({
    mutationFn: async (kind: 'setup' | 'java' | 'undo' | 'verify') => {
      if (!offline) throw Error('Stop the server first.');
      if (kind === 'verify') {
        await axiosInstance.post(url, { action: 'verify' });
        done();
        return;
      }
      if (kind === 'undo' && undo) {
        await preflight(server.image, undo.selected);
        await selectJar(undo.previous);
        setUndo(null);
        return 'Previous startup JAR selected. Java and pack files are unchanged.';
      }
      if (!plan || !image || (kind === 'setup' && !supported)) throw Error('No compatible runtime option.');
      step('Checking startup settings…');
      const expectedJar = kind === 'setup' && (fabric || native === 'Quilt') ? jar?.value : undefined;
      const fresh = await preflight(server.image, expectedJar);
      if (javaImage(fresh.egg.dockerImages, fresh.image, plan.java) !== image)
        throw Error('Egg images changed. Refresh and review the Java selection.');
      if (!compatible) {
        step('Applying Java ' + plan.java + '…');
        await updateDockerImage(uuid, image);
        update({ image });
        await preflight(image, expectedJar);
      }
      if (kind === 'java') return 'Java image updated.';
      step(native ? 'Queuing ' + native + ' installer…' : 'Verifying the Fabric launcher…');
      const { data } = await axiosInstance.post<{ filename?: string; queued?: boolean }>(url + '/runtime', plan);
      if (native) {
        if (!data.queued) throw Error('Installer status unknown. Check Console.');
        queue(true);
        return 'Installer queued. Follow installation in Console and refresh when it finishes. The server will remain stopped.';
      }
      if (!jar || !data.filename || !/^fabric-[0-9.]+-[a-f0-9]{12}\.jar$/.test(data.filename))
        throw Error('Invalid Fabric launcher response. Check Startup.');
      await preflight(image, jar.value);
      if (jar.value === data.filename) return 'The selected Fabric JAR passed SHA-256 verification.';
      step('Selecting the verified launcher…');
      await selectJar(data.filename);
      setUndo({ previous: jar.value, selected: data.filename });
      return 'Fabric launcher verified and selected. Previous JAR retained as ' + jar.value + '.';
    },
    onSettled: () => {
      step('');
      setReview(false);
    },
  });
  const disabled = !offline || action.isPending || queued;
  return (
    <section className='cf-managed'>
      <Group justify='space-between'>
        <h3>Server runtime</h3>
        <Link className='cf-link' to={'/server/' + server.uuidShort + '/startup'}>
          Startup settings ↗
        </Link>
      </Group>
      {!offline && <Alert>Stop Minecraft before changing the runtime or starting a verification.</Alert>}
      {setup.isLoading && <Loader size='sm' />}
      {setup.error && <Fail error={setup.error} retry={setup.refetch} />}
      {plan && (
        <Modal
          opened={review}
          onClose={() => !action.isPending && setReview(false)}
          centered
          title='Review runtime setup'
        >
          <Stack>
            <Text fw={600}>
              Minecraft {plan.game} · {plan.kind} {plan.loader} · {plan.pinned ? 'Pack requirement' : 'Suggested'}
            </Text>
            <Text size='sm' style={{ overflowWrap: 'anywhere' }}>
              Java {plan.java} · {compatible ? 'Keep' : 'Switch to'} {image}
            </Text>
            <Text size='sm'>
              {native
                ? 'Wings will replace libraries and ' +
                  (native === 'Quilt' ? 'server.jar, minecraft.jar and launcher properties' : 'unix_args.txt') +
                  '. Previous files go into a recovery folder.'
                : 'The panel will verify the Fabric launcher and select it for startup. The current JAR stays on disk.'}
            </Text>
            <Alert color='orange'>
              Back up the server first. Setup leaves it offline.{' '}
              {!compatible && 'If loader setup fails, the new Java image may remain selected.'}
            </Alert>
            {progress && <Text role='status'>{progress}</Text>}
            <Group justify='flex-end'>
              <Button variant='default' disabled={action.isPending} onClick={() => setReview(false)}>
                Cancel
              </Button>
              <Button loading={action.isPending} disabled={!offline || queued} onClick={() => action.mutate('setup')}>
                Apply runtime
              </Button>
            </Group>
          </Stack>
        </Modal>
      )}
      {plan && (
        <>
          <div className='cf-tags'>
            <span>Minecraft {plan.game}</span>
            <span>Java {plan.java}</span>
            {plan.loader && (
              <span>
                {plan.kind} {plan.loader} · {plan.pinned ? 'Pack requirement' : 'Suggested'}
              </span>
            )}
          </div>
          <div className='cf-row cf-wrap'>
            <div className='cf-grow'>
              <strong>Java image</strong>
              <small>{server.image}</small>
            </div>
            {compatible ? (
              <span className='cf-ok'>Matches Java {plan.java}</span>
            ) : image ? (
              <Button disabled={disabled} onClick={() => action.mutate('java')}>
                Use {image}
              </Button>
            ) : (
              <Text size='sm'>No matching egg image found</Text>
            )}
          </div>
          <div className='cf-row cf-wrap'>
            <div className='cf-grow'>
              <strong>{native ? 'Loader installer' : 'Startup JAR'}</strong>
              <small>
                {native && native !== 'Quilt'
                  ? '@unix_args.txt'
                  : (!jar?.isSecret && jar?.value) || 'Check startup settings'}
              </small>
            </div>
            {supported ? (
              <Button disabled={disabled || !image || setup.isFetching} onClick={() => setReview(true)}>
                Set up runtime
              </Button>
            ) : (
              <Text size='sm'>
                {native
                  ? 'Requires the ' +
                    native +
                    ' egg with ' +
                    (native === 'Quilt' ? 'SERVER_JARFILE set to server.jar' : '@unix_args.txt startup')
                  : 'Manual loader setup'}
              </Text>
            )}
          </div>
          <Text size='sm'>
            Java is based on Minecraft’s release metadata. Check the pack’s own requirements. Automatic setup uses a
            pinned loader when supplied, otherwise the recommended Forge release or a stable loader.
            {native &&
              ' Wings verifies the installer checksum and saves previous runtime files under .loader-…/previous. See Console for the exact path.'}{' '}
            Pack restores do not change runtime settings.
          </Text>
        </>
      )}
      {undo && jar?.value === undo.selected && (
        <Group>
          <Button disabled={disabled} variant='default' onClick={() => action.mutate('undo')}>
            Restore previous JAR
          </Button>
          <Text size='sm'>Switch back to {undo.previous} before leaving this tab.</Text>
        </Group>
      )}
      {vars.error && <Fail error={vars.error} retry={vars.refetch} />}
      {action.error && (
        <Alert color='red'>
          {action.error instanceof Error && !('response' in action.error)
            ? action.error.message
            : httpErrorToHuman(action.error)}{' '}
          Check Java and startup settings before retrying.
        </Alert>
      )}
      {action.data && <Alert color='teal'>{action.data}</Alert>}
      <Group>
        <Button disabled={disabled || !installed} onClick={() => action.mutate('verify')}>
          Start and verify
        </Button>
        <Text size='sm'>
          Starts this server and checks the live console for up to five minutes. Success leaves it running.
        </Text>
      </Group>
    </section>
  );
}
