import type { AttricatRecord, BlueprintWithAttributes } from '../api';
import { recordPreviewDialogs, type RecordPreviewDialog } from '../constants';
import { DeleteRecordDialog } from './DeleteRecordDialog';
import { DuplicateRecordDialog } from './DuplicateRecordDialog';
import { ReverseRecordDialog } from './ReverseRecordDialog';

/** The dialog a record's actions opened, if any. */
export const RecordPreviewDialogs = ({
  blueprint,
  canCreate,
  dialog,
  onClose,
  onDeleted,
  onDuplicated,
  recordId,
  reversalAttribute,
}: {
  blueprint: BlueprintWithAttributes['blueprint'] | undefined;
  canCreate: boolean;
  dialog: RecordPreviewDialog | undefined;
  onClose: () => void;
  onDeleted: () => unknown;
  /** Also called with a reversal, which opens as a duplicate does. */
  onDuplicated: (copy: AttricatRecord) => void;
  recordId: string;
  reversalAttribute: string | undefined;
}) => {
  const openCreated = (created: AttricatRecord) => {
    onClose();
    onDuplicated(created);
  };
  switch (dialog) {
    case recordPreviewDialogs.duplicate:
      return (
        <DuplicateRecordDialog
          blueprint={canCreate ? blueprint : undefined}
          recordId={recordId}
          onClose={onClose}
          onDuplicated={openCreated}
        />
      );
    case recordPreviewDialogs.reverse:
      return (
        blueprint &&
        reversalAttribute && (
          <ReverseRecordDialog
            blueprintCode={blueprint.code}
            recordId={recordId}
            reversalAttribute={reversalAttribute}
            onClose={onClose}
            onReversed={openCreated}
          />
        )
      );
    case recordPreviewDialogs.delete:
      return (
        <DeleteRecordDialog
          recordId={recordId}
          onClose={onClose}
          onDeleted={() => {
            onClose();
            return onDeleted();
          }}
        />
      );
    case undefined:
      return null;
  }
};
