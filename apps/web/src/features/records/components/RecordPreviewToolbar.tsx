import { Box } from '@mui/material';
import type { ReactNode } from 'react';
import { RecordActionsMenu } from './RecordActionsMenu';
import { LinkedCreateActions } from './LinkedCreateActions';
import { RecordPublishControls } from './RecordPublishControls';
import type { RecordPublications } from './useRecordPublications';

type Props = {
  /** The record's blueprint, to open and to create another record of. */
  blueprint?: {
    id: string;
    code: string;
    name: string;
    /** Its `linked_create` view offers to create records linking here. */
    views?: Record<string, unknown>;
  };
  recordId: string;
  onOpenAgent: () => void;
  schemaOutdated?: boolean;
  /** The record has loaded, so an agent can be asked about it. */
  loaded: boolean;
  /** The caller may change this record (duplicate it or upgrade its blueprint). */
  canWrite: boolean;
  /** The caller may create records in the workspace. */
  canCreate: boolean;
  /** The caller may ask an agent about the record. */
  canAskAgent: boolean;
  /** Why agents cannot run; disables asking and says so in its tooltip. */
  agentsUnavailableReason?: string;
  /** Absent when the record's blueprint does not allow duplicates. */
  onDuplicate?: () => void;
  /** Reverses a movement record; given when the record can be reversed. */
  onReverse?: () => void;
  canDelete: boolean;
  onDelete: () => void;
  canPublish: boolean;
  publications: RecordPublications;
  /** Extension header actions, offered in the actions menu. */
  extensionActions?: ReactNode;
};

/**
 * The record's publication status and Actions menu, placed at the end of the
 * page header's actions row. Where that row spans the page, as on a phone,
 * the menu keeps to its right edge.
 */
export const RecordPreviewToolbar = ({
  blueprint,
  recordId,
  onOpenAgent,
  schemaOutdated,
  loaded,
  canWrite,
  canCreate,
  canAskAgent,
  agentsUnavailableReason,
  onDuplicate,
  onReverse,
  canDelete,
  onDelete,
  canPublish,
  publications,
  extensionActions,
}: Props) => {
  return (
    <>
      <RecordPublishControls
        canPublish={canPublish}
        publications={publications}
      />
      <Box sx={{ display: 'flex', gap: 1, ml: 'auto' }}>
        <LinkedCreateActions
          canCreate={canCreate}
          recordId={recordId}
          views={blueprint?.views}
        />
        <RecordActionsMenu
          agentsUnavailableReason={agentsUnavailableReason}
          blueprint={blueprint}
          canCreate={canCreate}
          canDelete={canDelete}
          canWrite={canWrite}
          extensionActions={extensionActions}
          onAskAgent={loaded && canAskAgent ? onOpenAgent : undefined}
          onDelete={onDelete}
          onDuplicate={onDuplicate}
          onReverse={onReverse}
          publications={canPublish ? publications : undefined}
          recordId={recordId}
          schemaOutdated={schemaOutdated}
        />
      </Box>
    </>
  );
};
