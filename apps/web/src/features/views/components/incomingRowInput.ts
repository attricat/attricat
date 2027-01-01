import type { KeyboardEvent } from 'react';
import { isComposing } from '../../../components/isComposing';

/** Focuses the first control of a row whose cells are typed into. */
export const focusFirstRowControl = (row: HTMLElement | null) =>
  row
    ?.querySelector<HTMLElement>('input:not([type="hidden"]), button')
    ?.focus();

/** Enter in a cell's input, rather than in the list the input has open. */
export const isEnterInCell = (event: KeyboardEvent<HTMLElement>) =>
  event.key === 'Enter' &&
  !isComposing(event) &&
  event.target instanceof HTMLInputElement &&
  event.target.getAttribute('aria-expanded') !== 'true';
