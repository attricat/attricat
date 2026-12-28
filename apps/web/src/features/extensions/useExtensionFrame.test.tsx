// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { clientConfigQueryKey, seedClientConfig } from '../../app/clientConfig';
import { reportExtensionFrameFailure, type ExtensionContribution } from './api';
import { extensionMessageTypes, frameFailureKinds } from './constants';
import { useExtensionFrame } from './useExtensionFrame';

vi.mock('@tanstack/react-router', () => ({ useNavigate: () => vi.fn() }));
vi.mock('./api', () => ({
  getExtensionArtifact: vi.fn(async () => 'export const mount = () => {};'),
  reportExtensionFrameFailure: vi.fn(async () => undefined),
}));

const contribution: ExtensionContribution = {
  contribution_key: 'example.extension:panel',
  display_order: 0,
  navigation_group: null,
  capabilities: [],
  configuration: { mode: 'compact' },
  extension_id: 'example.extension',
  extension_name: 'Example Extension',
  id: 'panel',
  kind: 'panel',
  outlet: 'blueprint_panel',
  view: null,
  release_id: '11111111-1111-4111-8111-111111111111',
  route: null,
  title: 'Example panel',
  version: 1,
  invoke: null,
  when: null,
  confirm: null,
  accepts: [],
  operation_scope: null,
  icon: null,
  translations: {},
  cell: null,
  editor: null,
  rendering: null,
  ui_kit: null,
  artifact_revision: null,
};

const Frame = ({ contribution }: { contribution: ExtensionContribution }) => {
  const { errorKey, frameKey, handleFrameLoad, iframeRef } = useExtensionFrame({
    contribution,
    context: {},
  });
  return (
    <>
      {errorKey && <p role="alert">{errorKey}</p>}
      <iframe
        key={frameKey}
        onLoad={handleFrameLoad}
        ref={iframeRef}
        title="frame"
      />
    </>
  );
};

/** Loads the current frame and returns its `postMessage` spy. */
const loadFrame = () => {
  const frame = screen.getByTitle('frame') as HTMLIFrameElement;
  const postMessage = vi.spyOn(frame.contentWindow!, 'postMessage');
  fireEvent.load(frame);
  return { frame, postMessage };
};

const inits = (postMessage: ReturnType<typeof loadFrame>['postMessage']) =>
  postMessage.mock.calls.filter(
    ([message]) =>
      (message as { type?: string }).type === extensionMessageTypes.init,
  );

describe('useExtensionFrame', () => {
  beforeEach(() => vi.mocked(reportExtensionFrameFailure).mockClear());

  it('loads a new frame instead of initialising the same one twice', async () => {
    const client = new QueryClient();
    const tree = (next: ExtensionContribution) => (
      <QueryClientProvider client={client}>
        <Frame contribution={next} />
      </QueryClientProvider>
    );
    const { rerender } = render(tree(contribution));
    const first = loadFrame();
    await waitFor(() => expect(inits(first.postMessage)).toHaveLength(1));

    // A refetch with an equal contribution keeps the running frame.
    rerender(tree({ ...contribution }));
    expect(screen.getByTitle('frame')).toBe(first.frame);

    rerender(tree({ ...contribution, configuration: { mode: 'wide' } }));
    expect(screen.getByTitle('frame')).not.toBe(first.frame);
    const second = loadFrame();
    await waitFor(() => expect(inits(second.postMessage)).toHaveLength(1));
    expect(inits(second.postMessage)[0][0]).toMatchObject({
      configuration: { mode: 'wide' },
    });
    expect(inits(first.postMessage)).toHaveLength(1);
  });

  it('sends the web URL of the deployment, or null when it is unknown', async () => {
    const webUrl = 'https://attricat.test';
    const configured = new QueryClient();
    seedClientConfig(configured, {
      default_language: null,
      sign_in_workspace: null,
      faro: null,
      web_url: webUrl,
      billing_url: null,
    });
    // Nothing observes the settings, and frames may open much later.
    expect(
      configured.getQueryCache().find({ queryKey: clientConfigQueryKey })
        ?.gcTime,
    ).toBe(Infinity);
    for (const [client, expected] of [
      [configured, webUrl],
      [new QueryClient(), null],
    ] as const) {
      const { unmount } = render(
        <QueryClientProvider client={client}>
          <Frame contribution={contribution} />
        </QueryClientProvider>,
      );
      const { postMessage } = loadFrame();
      await waitFor(() => expect(inits(postMessage)).toHaveLength(1));
      expect(inits(postMessage)[0][0]).toMatchObject({
        deployment: { web_url: expected },
      });
      unmount();
    }
  });

  it.each([
    [
      'could not start',
      [],
      'extensions.startFailed',
      frameFailureKinds.startFailed,
    ],
    [
      'stopped working after it started',
      [extensionMessageTypes.ready],
      'extensions.stoppedWorking',
      frameFailureKinds.stoppedWorking,
    ],
  ])(
    'says the frame %s when it reports an error, and reports it once',
    async (_, before, errorKey, kind) => {
      // A report that fails changes nothing the viewer sees.
      vi.mocked(reportExtensionFrameFailure).mockRejectedValueOnce(
        new Error('offline'),
      );
      render(
        <QueryClientProvider client={new QueryClient()}>
          <Frame contribution={contribution} />
        </QueryClientProvider>,
      );
      const { postMessage } = loadFrame();
      await waitFor(() => expect(inits(postMessage)).toHaveLength(1));
      const [, , transfer] = inits(postMessage)[0] as unknown[];
      const port = (transfer as MessagePort[])[0];
      for (const type of before) port.postMessage({ type });
      port.postMessage({ type: extensionMessageTypes.error, error: 'boom' });

      expect((await screen.findByRole('alert')).textContent).toBe(errorKey);
      port.postMessage({ type: extensionMessageTypes.error, error: 'again' });
      await waitFor(() =>
        expect(reportExtensionFrameFailure).toHaveBeenCalledWith(
          contribution.extension_id,
          contribution.id,
          kind,
        ),
      );
      expect(reportExtensionFrameFailure).toHaveBeenCalledTimes(1);
      expect(screen.getByRole('alert').textContent).toBe(errorKey);
    },
  );
});
