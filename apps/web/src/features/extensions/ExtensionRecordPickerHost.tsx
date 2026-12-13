import { lazy, Suspense } from 'react';
import { pickerKinds, usePickerStore } from './pickerStore';

// Loaded when an extension first asks for a record or a blueprint, so the
// pickers and the record search they use stay out of the app's initial
// JavaScript.
const ExtensionRecordPickerDialog = lazy(() =>
  import('./ExtensionRecordPickerDialog').then(
    ({ ExtensionRecordPickerDialog }) => ({
      default: ExtensionRecordPickerDialog,
    }),
  ),
);
const ExtensionBlueprintPickerDialog = lazy(() =>
  import('./ExtensionBlueprintPickerDialog').then(
    ({ ExtensionBlueprintPickerDialog }) => ({
      default: ExtensionBlueprintPickerDialog,
    }),
  ),
);

/**
 * Draws the picker an extension opened with `records.pick` or
 * `blueprints.pick`. Mounted once in the application shell, like the action
 * dialog host. MUI returns focus to what had it before, the calling frame or
 * native control.
 */
export const ExtensionRecordPickerHost = () => {
  const pending = usePickerStore((state) => state.pending);
  const answer = usePickerStore((state) => state.answer);
  if (!pending) return null;
  return (
    <Suspense fallback={null}>
      {pending.kind === pickerKinds.blueprint ? (
        <ExtensionBlueprintPickerDialog onAnswer={answer} request={pending} />
      ) : (
        <ExtensionRecordPickerDialog onAnswer={answer} request={pending} />
      )}
    </Suspense>
  );
};
