import { useSyncExternalStore } from 'react';

const subscribe = (onChange: () => void) => {
  document.addEventListener('visibilitychange', onChange);
  return () => document.removeEventListener('visibilitychange', onChange);
};
const isVisible = () => document.visibilityState !== 'hidden';
// Rendered without a document, the page counts as visible.
const isVisibleOnServer = () => true;

/** Whether the page is showing, as opposed to a hidden or minimized tab. */
export const usePageVisible = () =>
  useSyncExternalStore(subscribe, isVisible, isVisibleOnServer);
