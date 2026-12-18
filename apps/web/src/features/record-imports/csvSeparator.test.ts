import { describe, expect, it } from 'vitest';
import { csvSeparators } from './constants';
import { csvSeparatorFor } from './csvSeparator';

describe('csvSeparatorFor', () => {
  it('splits on semicolons where a comma marks decimals', () => {
    expect(csvSeparatorFor('pl-PL')).toBe(csvSeparators.semicolon);
    expect(csvSeparatorFor('de-DE')).toBe(csvSeparators.semicolon);
  });

  it('splits on commas where a dot marks decimals', () => {
    expect(csvSeparatorFor('en-US')).toBe(csvSeparators.comma);
  });
});
