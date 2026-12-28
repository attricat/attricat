import { Suspense } from 'react';
import { useActionDialogStore } from './actionDialogStore';
import { lazyComponent } from '../../components/lazyComponent';

// Loaded when an action first opens a dialog, so the dialog and the extension
// UI it shows stay out of the app's initial JavaScript.
const ExtensionActionDialog = lazyComponent(
  () => import('./ExtensionActionDialog'),
  'ExtensionActionDialog',
);

/**
 * Host-managed dialog an extension's action opens. It is mounted once in the
 * application shell, so it outlives the menu, row or selection toolbar that
 * opened it. The action's context is captured when it opens and never changes.
 */
export const ExtensionActionDialogHost = () => {
  const dialog = useActionDialogStore((state) => state.dialog);
  const close = useActionDialogStore((state) => state.close);
  if (!dialog) return null;
  return (
    <Suspense fallback={null}>
      <ExtensionActionDialog dialog={dialog} key={dialog.key} onClose={close} />
    </Suspense>
  );
};
