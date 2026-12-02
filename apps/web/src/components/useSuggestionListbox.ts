import { useId, useLayoutEffect, useRef } from 'react';

/**
 * The IDs of a listbox of suggestions an input controls through
 * `aria-activedescendant`, keeping the active option (none when negative)
 * scrolled into view.
 */
export const useSuggestionListbox = (activeIndex: number) => {
  const listboxId = useId();
  const optionId = (index: number) => `${listboxId}-option-${index}`;
  const listRef = useRef<HTMLUListElement>(null);
  useLayoutEffect(() => {
    if (activeIndex < 0) return;
    listRef.current
      ?.querySelector(`#${CSS.escape(optionId(activeIndex))}`)
      ?.scrollIntoView({ block: 'nearest' });
  });
  return { listboxId, listRef, optionId };
};
