import { describe, expect, it } from 'vitest';
import '../i18n';
import { isErasedAccount, personName } from './personName';

const erasedEmail =
  'deleted+0b0e6a5c-6d0e-4a55-9d2b-3f1f4f5a6b7c@attricat.invalid';

describe('personName', () => {
  it('falls back when the display name is missing or blank', () => {
    expect(personName('Ada', 'ada@example.com')).toBe('Ada');
    expect(personName(null, 'ada@example.com')).toBe('ada@example.com');
    expect(personName('  ', 'ada@example.com')).toBe('ada@example.com');
  });

  it('names a deleted account instead of showing its placeholder', () => {
    expect(personName(null, erasedEmail)).toBe('Deleted user');
    expect(isErasedAccount(erasedEmail)).toBe(true);
    // Only the exact placeholder counts: a person may hold a similar address.
    expect(isErasedAccount('deleted+me@example.com')).toBe(false);
    expect(isErasedAccount('system+1@attricat.invalid')).toBe(false);
    expect(isErasedAccount(undefined)).toBe(false);
  });
});
