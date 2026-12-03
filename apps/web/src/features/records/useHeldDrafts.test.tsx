// @vitest-environment jsdom
import { act, renderHook } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { useHeldDrafts } from './useHeldDrafts';

const renderDrafts = (codes: string[]) => {
  const onChange = vi.fn();
  const hook = renderHook((editable) => useHeldDrafts(editable, onChange), {
    initialProps: codes,
  });
  return { ...hook, onChange };
};

describe('useHeldDrafts', () => {
  it('holds a draft until its field lets go of it', () => {
    const { result, onChange } = renderDrafts(['price']);
    act(() => result.current.hold('price', 'abc'));
    expect(result.current.drafts).toEqual({ price: 'abc' });
    expect(onChange).toHaveBeenLastCalledWith(true);
    act(() => result.current.hold('price', undefined));
    expect(result.current.hasDrafts).toBe(false);
    expect(onChange).toHaveBeenLastCalledWith(false);
  });

  it('keeps an empty draft, as of a cleared required field', () => {
    const { result } = renderDrafts(['price']);
    act(() => result.current.hold('price', ''));
    expect(result.current.codes).toEqual(['price']);
  });

  it('does not count drafts of fields that stopped being editable', () => {
    const { result, rerender, onChange } = renderDrafts(['price']);
    act(() => result.current.hold('price', 'abc'));
    rerender([]);
    expect(result.current.hasDrafts).toBe(false);
    expect(onChange).toHaveBeenLastCalledWith(false);
  });

  it('forgets only the drafts that were replaced', () => {
    const { result } = renderDrafts(['price', 'weight']);
    act(() => result.current.hold('price', 'abc'));
    act(() => result.current.hold('weight', 'def'));
    act(() => result.current.forget(['price']));
    expect(result.current.drafts).toEqual({ weight: 'def' });
  });

  it('reports no held drafts once the fields are gone', () => {
    const { result, unmount, onChange } = renderDrafts(['price']);
    act(() => result.current.hold('price', 'abc'));
    unmount();
    expect(onChange).toHaveBeenLastCalledWith(false);
  });
});
