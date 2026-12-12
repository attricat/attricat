import { lazy, Suspense } from 'react';
import { useRecordPickerStore } from './recordPickerStore';

// Loaded when an extension first asks for a record, so the picker and the
// record search it uses stay out of the app's initial JavaScript.
const ExtensionRecordPickerDialog = lazy(() =>
  import('./ExtensionRecordPickerDialog').then(
    ({ ExtensionRecordPickerDialog }) => ({
      default: ExtensionRecordPickerDialog,
    }),
  ),
);

/**
 * Draws the record picker an extension opened with `records.pick`. Mounted
 * once in the application shell, like the action dialog host. MUI returns
 * focus to what had it before, the calling frame or native control.
 */
export const ExtensionRecordPickerHost = () => {
  const pending = useRecordPickerStore((state) => state.pending);
  const answer = useRecordPickerStore((state) => state.answer);
  if (!pending) return null;
  return (
    <Suspense fallback={null}>
      <ExtensionRecordPickerDialog onAnswer={answer} request={pending} />
    </Suspense>
  );
};
