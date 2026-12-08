import { afterEach, describe, expect, it } from 'vitest';
import i18n from '../i18n';
import {
  activeFormatLocale,
  resolveFormatLocale,
  useFormatLocalePreference,
} from './formatLocale';
import { formatNumber } from './numberFormat';

// Intl separates groups with no-break spaces in several locales.
const plain = (text: string) => text.replace(/[\u00a0\u202f]/g, ' ');

afterEach(async () => {
  useFormatLocalePreference.setState({ preference: null });
  await i18n.changeLanguage('en');
});

describe('formatNumber', () => {
  it('uses the separators of the named format', () => {
    expect(formatNumber(1234567.89, { locale: 'en-US' })).toBe('1,234,567.89');
    expect(plain(formatNumber(1234567.89, { locale: 'pl-PL' }))).toBe(
      '1 234 567,89',
    );
    expect(formatNumber(1234567.89, { locale: 'de-DE' })).toBe('1.234.567,89');
  });

  it('never rounds a stored value and leaves four-digit numbers ungrouped', () => {
    expect(formatNumber(1.1, { locale: 'en-US' })).toBe('1.1');
    expect(formatNumber(0.123456789, { locale: 'pl-PL' })).toBe('0,123456789');
    expect(formatNumber(1990, { locale: 'en-US' })).toBe('1990');
    expect(formatNumber(-12345, { locale: 'en-US' })).toBe('-12,345');
  });

  it('shows exactly the asked precision and whole counts', () => {
    expect(formatNumber(2.5, { locale: 'pl-PL', precision: 2 })).toBe('2,50');
    expect(formatNumber(1234, { locale: 'en-US', style: 'count' })).toBe(
      '1,234',
    );
  });

  it('follows the language until the account names a format', async () => {
    await i18n.changeLanguage('pl');
    expect(activeFormatLocale()).toBe('pl');
    expect(formatNumber(2.5)).toBe('2,5');
    useFormatLocalePreference.getState().setPreference('en-GB');
    expect(activeFormatLocale()).toBe('en-GB');
    expect(formatNumber(2.5)).toBe('2.5');
  });

  it('ignores a stored format the browser cannot use', () => {
    expect(resolveFormatLocale('not a locale', 'en')).toBe('en');
    expect(resolveFormatLocale(null, 'pl')).toBe('pl');
    expect(resolveFormatLocale('de-CH', 'pl')).toBe('de-CH');
  });
});

describe('numbers in translated sentences', () => {
  it('read in the regional format while plurals follow the number', async () => {
    i18n.addResourceBundle('en', 'translation', {
      numberFormatTest_one: '{{count}} row of {{total}}',
      numberFormatTest_other: '{{count}} rows of {{total}}, {{label}}',
    });
    useFormatLocalePreference.getState().setPreference('de-DE');
    expect(
      i18n.t('numberFormatTest', { count: 12345, total: 2.5, label: 'x1' }),
    ).toBe('12.345 rows of 2,5, x1');
    expect(i18n.t('numberFormatTest', { count: 1, total: 1990 })).toBe(
      '1 row of 1990',
    );
  });
});
