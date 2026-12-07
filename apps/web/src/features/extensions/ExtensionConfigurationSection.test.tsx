// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import type { JsonEditorProps } from '../../components/JsonEditor';
import { ExtensionConfigurationSection } from './ExtensionConfigurationSection';
import {
  configureExtension,
  extensionConfigurationEditor,
  type ExtensionInstallation,
} from './managementApi';
import type { ExtensionContribution } from './api';

vi.mock('./managementApi', () => ({
  configureExtension: vi.fn(),
  extensionConfigurationEditor: vi.fn(),
  extensionConfigurationEditorArtifact: vi.fn(),
}));
const stopConfigurationHost = vi.hoisted(() => vi.fn());
vi.mock('./native/nativeRuntime', () => ({ stopConfigurationHost }));
// The Worker and UI kit are covered by the native runtime's own tests; this
// stand-in shows the context it was given and proposes or fails on request.
vi.mock('./native/NativeUi', () => ({
  NativeUi: ({
    context,
    onFailure,
    onPropose,
  }: {
    context: { configuration: unknown; read_only: boolean; schema: unknown };
    onFailure: (code: string) => void;
    onPropose: (value: unknown) => void;
  }) => (
    <div role="group" aria-label="Extension form">
      <output>{JSON.stringify(context.configuration)}</output>
      <output>{context.read_only ? 'read-only' : 'editable'}</output>
      <output>{JSON.stringify(context.schema)}</output>
      <button onClick={() => onPropose({ region: 'jp' })} type="button">
        Propose
      </button>
      <button onClick={() => onFailure('start_failed')} type="button">
        Fail
      </button>
    </div>
  ),
}));
// Monaco has no layout in jsdom; Playwright covers the real editor.
vi.mock('../../components/JsonEditor', () => ({
  JsonEditor: ({
    defaultValue,
    error,
    label,
    onChange,
    readOnly,
  }: JsonEditorProps) => (
    <>
      <textarea
        aria-label={label}
        defaultValue={defaultValue}
        onChange={(event) => onChange(event.target.value)}
        readOnly={readOnly}
      />
      {error && <p>{error}</p>}
    </>
  ),
}));

const installation = {
  configuration: { region: 'eu', retries: 2 },
  manifest: {
    configuration: { version: 1, schema: { type: 'object' } },
  },
} as unknown as ExtensionInstallation;

const editor = {
  extension_id: 'example',
  extension_name: 'Example',
  id: 'settings',
  outlet: 'extension_configuration',
} as unknown as ExtensionContribution;

const renderSection = (canManage = true) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ExtensionConfigurationSection
        canManage={canManage}
        extensionId="example"
        installation={installation}
      />
    </QueryClientProvider>,
  );

describe('ExtensionConfigurationSection', () => {
  afterEach(() => vi.clearAllMocks());
  beforeEach(() => {
    vi.mocked(extensionConfigurationEditor).mockResolvedValue(null);
  });

  it('starts from the formatted configuration and saves the parsed JSON', async () => {
    vi.mocked(configureExtension).mockResolvedValue(installation);
    renderSection();
    const editor = (await screen.findByLabelText(
      'JSON configuration',
    )) as HTMLTextAreaElement;
    expect(editor.value).toBe('{\n  "region": "eu",\n  "retries": 2\n}');
    fireEvent.change(editor, { target: { value: '{"region":"us"}' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save configuration' }));
    await waitFor(() =>
      expect(configureExtension).toHaveBeenCalledWith('example', {
        region: 'us',
      }),
    );
  });

  it('keeps invalid JSON from the server', async () => {
    renderSection();
    fireEvent.change(await screen.findByLabelText('JSON configuration'), {
      target: { value: '{"region":' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save configuration' }));
    expect(
      await screen.findByText('Configuration must be valid JSON.'),
    ).toBeTruthy();
    expect(configureExtension).not.toHaveBeenCalled();
  });

  it('shows the configuration read-only without the manage permission', async () => {
    renderSection(false);
    expect(
      (
        (await screen.findByLabelText(
          'JSON configuration',
        )) as HTMLTextAreaElement
      ).readOnly,
    ).toBe(true);
    expect(
      (
        screen.getByRole('button', {
          name: 'Save configuration',
        }) as HTMLButtonElement
      ).disabled,
    ).toBe(true);
  });

  it('offers only JSON when the extension has no configuration form', async () => {
    renderSection();
    await screen.findByLabelText('JSON configuration');
    expect(screen.queryByRole('button', { name: 'Form' })).toBeNull();
  });

  it('opens the extension form on the draft and saves what it proposes', async () => {
    vi.mocked(extensionConfigurationEditor).mockResolvedValue(editor);
    vi.mocked(configureExtension).mockResolvedValue(installation);
    renderSection();
    const form = await screen.findByRole('group', { name: 'Extension form' });
    expect(form.textContent).toContain('{"region":"eu","retries":2}');
    expect(form.textContent).toContain('editable');
    expect(form.textContent).toContain('{"type":"object"}');
    expect(screen.queryByLabelText('JSON configuration')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Propose' }));
    // The JSON view shows the proposal, and saving sends it.
    fireEvent.click(screen.getByRole('button', { name: 'JSON' }));
    expect(
      (
        (await screen.findByLabelText(
          'JSON configuration',
        )) as HTMLTextAreaElement
      ).value,
    ).toBe('{\n  "region": "jp"\n}');
    fireEvent.click(screen.getByRole('button', { name: 'Save configuration' }));
    await waitFor(() =>
      expect(configureExtension).toHaveBeenCalledWith('example', {
        region: 'jp',
      }),
    );
  });

  it('shows JSON edits in the form', async () => {
    vi.mocked(extensionConfigurationEditor).mockResolvedValue(editor);
    renderSection();
    await screen.findByRole('group', { name: 'Extension form' });
    fireEvent.click(screen.getByRole('button', { name: 'JSON' }));
    fireEvent.change(await screen.findByLabelText('JSON configuration'), {
      target: { value: '{"region":"us"}' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Form' }));
    expect(
      screen.getByRole('group', { name: 'Extension form' }).textContent,
    ).toContain('{"region":"us"}');
  });

  it('keeps invalid JSON from the form', async () => {
    vi.mocked(extensionConfigurationEditor).mockResolvedValue(editor);
    renderSection();
    await screen.findByRole('group', { name: 'Extension form' });
    fireEvent.click(screen.getByRole('button', { name: 'JSON' }));
    fireEvent.change(await screen.findByLabelText('JSON configuration'), {
      target: { value: '{"region":' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Form' }));
    expect(
      await screen.findByText('Fix the JSON before you switch to the form.'),
    ).toBeTruthy();
    expect(screen.getByLabelText('JSON configuration')).toBeTruthy();
  });

  it('falls back to JSON when the form fails', async () => {
    vi.mocked(extensionConfigurationEditor).mockResolvedValue(editor);
    renderSection();
    await screen.findByRole('group', { name: 'Extension form' });
    fireEvent.click(screen.getByRole('button', { name: 'Fail' }));
    expect(await screen.findByLabelText('JSON configuration')).toBeTruthy();
    expect(
      screen.getByText(
        'The configuration form of Example could not load, so the configuration is shown as JSON.',
      ),
    ).toBeTruthy();
  });

  it('gives the form a read-only draft without the manage permission', async () => {
    vi.mocked(extensionConfigurationEditor).mockResolvedValue(editor);
    renderSection(false);
    const form = await screen.findByRole('group', { name: 'Extension form' });
    expect(form.textContent).toContain('read-only');
  });

  it("stops the form's Worker when the page leaves", async () => {
    vi.mocked(extensionConfigurationEditor).mockResolvedValue(editor);
    const { unmount } = renderSection();
    await screen.findByRole('group', { name: 'Extension form' });
    unmount();
    expect(stopConfigurationHost).toHaveBeenCalledWith(editor);
  });
});
