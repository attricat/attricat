// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import i18n, { languageStorageKey } from '../i18n';
import { type Session, updatePreferences } from '../features/auth/api';
import { authQueryKeys } from '../features/auth/queryKeys';
import { useFormatLocalePreference } from '../numbers/formatLocale';
import {
  useAccountPreferences,
  useChooseColorMode,
  useChooseLanguage,
} from './accountPreferences';
import { useColorMode } from './colorMode';

vi.mock('../features/auth/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../features/auth/api')>()),
  updatePreferences: vi.fn(),
}));

const session = (preferences: Partial<Session> = {}): Session => ({
  user_id: '123e4567-e89b-12d3-a456-426614174000',
  display_name: null,
  email: 'owner@example.test',
  time_zone: null,
  language: null,
  color_mode: null,
  format_locale: null,
  avatar: null,
  workspace_id: '123e4567-e89b-12d3-a456-426614174001',
  login_identifier: 'default.local',
  workspace_name: 'Default workspace',
  password_change_available: true,
  agents_configured: false,
  agents_enabled: true,
  two_step_pending: false,
  ...preferences,
});

const renderPreferences = (initial: Session | null) => {
  const client = new QueryClient();
  client.setQueryData(authQueryKeys.session(), initial);
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  const hooks = renderHook(
    () => {
      useAccountPreferences();
      return {
        chooseColorMode: useChooseColorMode(),
        chooseLanguage: useChooseLanguage(),
      };
    },
    { wrapper },
  );
  return { client, hooks };
};

afterEach(async () => {
  vi.mocked(updatePreferences).mockReset();
  localStorage.clear();
  useColorMode.setState({ preference: null });
  useFormatLocalePreference.setState({ preference: null });
  await i18n.changeLanguage('en');
});

describe('account preferences', () => {
  it('applies what the account stores to this browser', async () => {
    renderPreferences(
      session({ language: 'pl', color_mode: 'dark', format_locale: 'de-CH' }),
    );
    await waitFor(() => expect(i18n.resolvedLanguage).toBe('pl'));
    expect(useColorMode.getState().preference).toBe('dark');
    expect(useFormatLocalePreference.getState().preference).toBe('de-CH');
    // Remembered, so the sign-in page keeps the language after signing out.
    expect(localStorage.getItem(languageStorageKey)).toBe('pl');
  });

  it('leaves this browser as it is when the account stores nothing', async () => {
    useColorMode.setState({ preference: 'dark' });
    await i18n.changeLanguage('pl');
    renderPreferences(session());
    expect(i18n.resolvedLanguage).toBe('pl');
    expect(useColorMode.getState().preference).toBe('dark');
    expect(updatePreferences).not.toHaveBeenCalled();
  });

  it('saves a pick to the account', async () => {
    // Like the server, each answer carries every stored preference.
    let stored = session();
    vi.mocked(updatePreferences).mockImplementation((change) => {
      stored = { ...stored, ...change };
      return Promise.resolve(stored);
    });
    const { client, hooks } = renderPreferences(session());
    await act(() => hooks.result.current.chooseLanguage('pl'));
    act(() => hooks.result.current.chooseColorMode('dark'));
    expect(i18n.resolvedLanguage).toBe('pl');
    expect(useColorMode.getState().preference).toBe('dark');
    await waitFor(() =>
      expect(
        client.getQueryData<Session>(authQueryKeys.session()),
      ).toMatchObject({ language: 'pl', color_mode: 'dark' }),
    );
    expect(vi.mocked(updatePreferences).mock.calls).toEqual([
      [{ language: 'pl' }],
      [{ color_mode: 'dark' }],
    ]);
  });

  it('keeps a pick in this browser when nobody is signed in', async () => {
    const { hooks } = renderPreferences(null);
    await act(() => hooks.result.current.chooseLanguage('pl'));
    expect(i18n.resolvedLanguage).toBe('pl');
    expect(updatePreferences).not.toHaveBeenCalled();
  });

  it('keeps a pick the account refuses to store', async () => {
    vi.mocked(updatePreferences).mockRejectedValue(new Error('refused'));
    const { hooks } = renderPreferences(session({ color_mode: 'light' }));
    await waitFor(() =>
      expect(useColorMode.getState().preference).toBe('light'),
    );
    act(() => hooks.result.current.chooseColorMode('dark'));
    await waitFor(() => expect(updatePreferences).toHaveBeenCalled());
    await act(() => Promise.resolve());
    expect(useColorMode.getState().preference).toBe('dark');
  });

  it('formats by the language again after signing out', async () => {
    const { client } = renderPreferences(session({ format_locale: 'pl-PL' }));
    await waitFor(() =>
      expect(useFormatLocalePreference.getState().preference).toBe('pl-PL'),
    );
    act(() => client.setQueryData(authQueryKeys.session(), null));
    await waitFor(() =>
      expect(useFormatLocalePreference.getState().preference).toBeNull(),
    );
  });
});
