import { useEffect, useRef } from 'react';

/** Moves focus to the errors above a form, once they are shown. */
export const useFormErrorsFocus = () => {
  const errorsRef = useRef<HTMLDivElement>(null);
  // Set when the errors should take focus once they first render.
  const errorFocusPending = useRef(false);
  const focusErrors = () => {
    if (!errorsRef.current) {
      errorFocusPending.current = true;
      return;
    }
    errorsRef.current.focus({ preventScroll: true });
    errorsRef.current.scrollIntoView?.({ block: 'nearest' });
  };
  useEffect(() => {
    if (!errorFocusPending.current || !errorsRef.current) return;
    errorFocusPending.current = false;
    focusErrors();
  });
  return { errorsRef, focusErrors };
};
