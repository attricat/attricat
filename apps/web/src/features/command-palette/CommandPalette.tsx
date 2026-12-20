import { lazy, Suspense, useEffect, useState } from 'react';
import { useActionPaletteStore } from '../extensions/actionPaletteStore';

/** The key that opens the palette, with Ctrl or ⌘. */
const paletteKey = 'k';

// Loaded when the palette first opens, so the dialog and the action code it
// runs stay out of the app's initial JavaScript.
const CommandPaletteDialog = lazy(() =>
  import('./CommandPaletteDialog').then(({ CommandPaletteDialog }) => ({
    default: CommandPaletteDialog,
  })),
);

/**
 * Ctrl/⌘+K opens the command palette: a search of every record, the pages
 * and blueprints to jump to, and the extension actions the current page
 * offers.
 */
export const CommandPalette = () => {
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
      <CommandPaletteDialog
        onClose={() => setOpen(false)}
        onQueryChange={setQuery}
        open={open}
        query={query}
      />
    </Suspense>
  );
};
