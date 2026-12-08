import { lazy, Suspense, useEffect, useState } from 'react';
import { useActionPaletteStore } from './actionPaletteStore';

/** The key that opens the palette, with Ctrl or ⌘. */
const paletteKey = 'k';

// Loaded when the palette first opens, so the dialog and the action code it
// runs stay out of the app's initial JavaScript.
const ActionPaletteDialog = lazy(() =>
  import('./ActionPaletteDialog').then(({ ActionPaletteDialog }) => ({
    default: ActionPaletteDialog,
  })),
);

/**
 * Ctrl/⌘+K lists the extension actions the current page offers, the same
 * ones its menus and buttons show, and runs the chosen one.
 */
export const ActionPalette = () => {
  const open = useActionPaletteStore((state) => state.open);
  const setOpen = useActionPaletteStore((state) => state.setOpen);
  const [query, setQuery] = useState('');
  // Stays mounted once loaded, so closing keeps the dialog's exit transition.
  const [loaded, setLoaded] = useState(open);
  if (open && !loaded) setLoaded(true);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (
        event.key.toLowerCase() === paletteKey &&
        (event.ctrlKey || event.metaKey) &&
        !event.altKey
      ) {
        event.preventDefault();
        setQuery('');
        setOpen(true);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [setOpen]);
  if (!loaded) return null;
  return (
    <Suspense fallback={null}>
      <ActionPaletteDialog
        onClose={() => setOpen(false)}
        onQueryChange={setQuery}
        open={open}
        query={query}
      />
    </Suspense>
  );
};
