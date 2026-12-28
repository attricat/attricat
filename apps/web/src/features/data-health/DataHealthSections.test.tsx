// @vitest-environment jsdom
import type { UseQueryResult } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import i18n from '../../i18n';
import { FreshnessSection } from './DataHealthSections';
import type { FreshnessBand } from './schemas';

afterEach(() => i18n.changeLanguage('en'));

describe('FreshnessSection', () => {
  it('names the age bands in the chosen language', async () => {
    await i18n.changeLanguage('pl');
    const query = {
      data: [
        { label: '0-29 days', records: 3 },
        { label: '180+ days', records: 1 },
        { label: 'a later band', records: 2 },
      ],
      error: null,
    } as unknown as UseQueryResult<FreshnessBand[]>;
    render(<FreshnessSection query={query} />);
    expect(screen.getByText('0–29 dni')).toBeTruthy();
    expect(screen.getByText('180 dni i więcej')).toBeTruthy();
    // A band this version does not know keeps the server's label.
    expect(screen.getByText('a later band')).toBeTruthy();
  });

  it('groups the digits of large counts', () => {
    const query = {
      data: [{ label: '0-29 days', records: 1234567 }],
      error: null,
    } as unknown as UseQueryResult<FreshnessBand[]>;
    render(<FreshnessSection query={query} />);
    expect(screen.getByText('1,234,567')).toBeTruthy();
  });
});
