// @vitest-environment jsdom
import { renderHook } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import '../../i18n';
import { useInlineSaveErrors } from './useInlineSaveErrors';

const errorsFor = (saves: Parameters<typeof useInlineSaveErrors>[0]) =>
  renderHook(() => useInlineSaveErrors(saves, ['price'])).result.current;

describe('useInlineSaveErrors', () => {
  it('does not mark changes that are still being saved', () => {
    const errors = errorsFor({
      conflict: false,
      error: null,
      pending: { price: '1' },
    });
    expect(errors.fieldErrors).toEqual({});
    expect(errors.generalError).toBeUndefined();
  });

  it('marks pending fields and shows an error no field explains', () => {
    const error = new Error('Offline');
    const errors = errorsFor({
      conflict: false,
      error,
      pending: { price: '1' },
    });
    expect(Object.keys(errors.fieldErrors)).toEqual(['price']);
    expect(errors.generalError).toBe(error);
  });

  it('leaves a conflict to its own notice', () => {
    const errors = errorsFor({
      conflict: true,
      error: new Error('Changed'),
      pending: { price: '1' },
    });
    expect(errors.generalError).toBeUndefined();
  });
});
