// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { updatePreferences } from '../auth/api';
import { useFormatLocalePreference } from '../../numbers/formatLocale';
import { NumberFormatPreference } from './NumberFormatPreference';

vi.mock('../auth/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../auth/api')>()),
  updatePreferences: vi.fn(),
}));

const renderPreference = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <NumberFormatPreference disabled={false} />
    </QueryClientProvider>,
  );

afterEach(() => {
  vi.mocked(updatePreferences).mockReset();
  useFormatLocalePreference.setState({ preference: null });
});

describe('NumberFormatPreference', () => {
  it('follows the language until a format is picked', () => {
    renderPreference();
    expect(
      screen.getByRole('combobox', { name: 'Number format' }).textContent,
    ).toBe('Automatic (follows the language: 1,234,567.89)');
    expect(
      screen.getByText(
        'Numbers read 1,234,567.89; four-digit numbers such as years read 1990.',
      ),
    ).toBeTruthy();
  });

  it('saves a picked format to the account', async () => {
    vi.mocked(updatePreferences).mockReturnValue(new Promise(() => undefined));
    renderPreference();
    await userEvent.click(
      screen.getByRole('combobox', { name: 'Number format' }),
    );
    await userEvent.click(
      await screen.findByRole('option', { name: /^German \(Germany\)/ }),
    );
    await waitFor(() =>
      expect(updatePreferences).toHaveBeenCalledWith({
        format_locale: 'de-DE',
      }),
    );
  });

  it('shows and clears a format stored outside the list', async () => {
    vi.mocked(updatePreferences).mockReturnValue(new Promise(() => undefined));
    useFormatLocalePreference.setState({ preference: 'fr-CH' });
    renderPreference();
    const picker = screen.getByRole('combobox', { name: 'Number format' });
    expect(picker.textContent).toMatch(/^Swiss French: /);
    await userEvent.click(picker);
    await userEvent.click(
      await screen.findByRole('option', { name: /^Automatic/ }),
    );
    await waitFor(() =>
      expect(updatePreferences).toHaveBeenCalledWith({ format_locale: null }),
    );
  });
});
