import { describe, expect, it } from 'vitest';
import en from './locales/en.json';
import pl from './locales/pl.json';
import signInHintsEn from './locales/signInHints.en.json';
import signInHintsPl from './locales/signInHints.pl.json';

const leafKeys = (value: unknown, prefix = ''): string[] => {
  if (!value || typeof value !== 'object' || Array.isArray(value))
    return [prefix];
  return Object.entries(value).flatMap(([key, child]) =>
    leafKeys(child, prefix ? `${prefix}.${key}` : key),
  );
};

const pluralBase = (key: string) => key.replace(/_(one|few|many|other)$/, '');

describe('translations', () => {
  it.each([
    ['app', en, pl],
    ['sign-in hint', signInHintsEn, signInHintsPl],
  ])('keeps English and Polish %s keys aligned', (_name, first, second) => {
    const english = new Set(leafKeys(first));
    const polish = new Set(leafKeys(second));

    expect([...english].filter((key) => !polish.has(key))).toEqual([]);
    const englishBases = new Set([...english].map(pluralBase));
    expect(
      [...polish].filter((key) => !englishBases.has(pluralBase(key))),
    ).toEqual([]);
  });
});
