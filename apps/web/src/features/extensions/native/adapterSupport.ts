import { useEffect, useRef, type ReactNode } from 'react';

/** What the host gives every element adapter. */
export type AdapterProps = {
  /** Validated props, with each declared default filled in. */
  props: Record<string, unknown>;
  /** Drawn children: elements, or the element's plain text. */
  children: ReactNode;
  slots: Record<string, ReactNode>;
  /** Sends a declared event with the payload the adapter builds. */
  emit: (event: string, payload: unknown) => void;
  /** Whether the extension listens for an event. */
  listens: (event: string) => boolean;
  /** Hands the element's declared methods to the receiver. */
  /** Returns what stops offering them. */
  provideMethods: (methods: Record<string, () => void>) => () => void;
};

export const text = (value: unknown) =>
  typeof value === 'string' ? value : undefined;

export const flag = (value: unknown) => value === true;

/** Calls `focus` on a host input when the extension asks for it. */
export const useFocusMethod = <T extends HTMLElement = HTMLElement>(
  provideMethods: AdapterProps['provideMethods'],
) => {
  const ref = useRef<T>(null);
  useEffect(
    () => provideMethods({ focus: () => ref.current?.focus() }),
    [provideMethods],
  );
  return ref;
};
