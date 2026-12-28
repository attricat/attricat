import type { KeyboardEvent } from 'react';

/** The key code browsers report for a key the input method handles. */
const inputMethodKeyCode = 229;

/**
 * Whether a key press belongs to an input method, such as Enter confirming
 * Japanese text or Escape cancelling it, so a shortcut must not act on it.
 * Safari ends the composition before that Enter and tells only by key code.
 */
export const isComposing = ({ nativeEvent }: KeyboardEvent) =>
  nativeEvent.isComposing || nativeEvent.keyCode === inputMethodKeyCode;
