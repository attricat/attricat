import type { ComponentProps } from 'react';
import { ApiErrorAlert } from '../../../components/ApiErrorAlert';
import type { Attribute } from '../api';
import type {
  useConflictChoice,
  useRecordFieldSaves,
} from '../useRecordFieldSaves';
import { SaveConflictAlert } from './SaveConflictAlert';

/** Asks how to continue after a change elsewhere to the pending fields. */
export const RecordSaveConflict = ({
  attributes,
  choice,
  errorSx,
  latest,
  saves,
}: {
  /** The attributes that can be changed here. */
  attributes: readonly Attribute[];
  choice: ReturnType<typeof useConflictChoice>;
  errorSx?: ComponentProps<typeof ApiErrorAlert>['sx'];
  latest: ComponentProps<typeof SaveConflictAlert>['latest'];
  saves: ReturnType<typeof useRecordFieldSaves>;
}) => (
  <>
    <SaveConflictAlert
      attributes={attributes.filter(
        (attribute) =>
          attribute.code in saves.pending &&
          saves.conflictedFields.includes(attribute.code),
      )}
      disabled={choice.isPending}
      latest={latest}
      onResolve={(resolution) => choice.mutate(resolution)}
      pending={saves.pending}
    />
    <ApiErrorAlert error={choice.error} sx={errorSx} />
  </>
);
