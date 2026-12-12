import { describe, expect, it } from 'vitest';
import '../../../i18n';
import { parseStarRating, validateStarRating } from './starRating';

describe('star rating policy', () => {
  it.each([
    [0, 0],
    [10, 10],
    ['0', 0],
    [' 7 ', 7],
    ['10', 10],
  ])('reads %j as a rating', (value, rating) => {
    expect(parseStarRating(value)).toBe(rating);
  });

  it.each([-1, 11, 2.5, '11', '-1', '2.5', '1e1', '', 'seven', null, [3]])(
    'leaves %j as it is',
    (value) => {
      expect(parseStarRating(value)).toBeUndefined();
    },
  );

  it('accepts an unset value and ratings on the scale only', () => {
    expect(validateStarRating('')).toBeUndefined();
    expect(validateStarRating('0')).toBeUndefined();
    expect(validateStarRating('10')).toBeUndefined();
    expect(validateStarRating('11')).toBe(
      'Choose a whole number of stars from 0 to 10.',
    );
  });
});
