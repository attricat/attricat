import { Chip } from '@mui/material';
import type { MouseEvent } from 'react';
import { smallChipIconSize } from '../../../components/iconSizes';
import { NewTabIcon } from '../../../components/NewTabIcon';
import { RouterChip } from '../../../components/RouterLink';
import { linkedRecordChipSx, relatedRecordLinkProps } from '../linkedRecord';

/** A selected record; `itemProps` are the Autocomplete's props for the chip. */
export const RelationshipAutocompleteChip = ({
  compact,
  itemProps,
  label,
  linkToRecord,
  onRemove,
  recordId,
}: {
  compact: boolean;
  itemProps: object;
  label: string;
  /** Opens the record in a new tab. */
  linkToRecord: boolean;
  /** Absent when the selection cannot change. */
  onRemove?: () => void;
  recordId: string;
}) => {
  const chipProps = {
    ...itemProps,
    label,
    // Replaces the onDelete `itemProps` carries, also when absent.
    onDelete:
      onRemove &&
      ((event: MouseEvent) => {
        // The delete icon of a linked chip sits inside the link.
        event.preventDefault();
        onRemove();
      }),
    size: 'small',
    // The full label, for when it ends in an ellipsis.
    title: label,
    sx: {
      maxWidth: '100%',
      minWidth: compact ? 0 : undefined,
      // A table cell keeps its chips small.
      ...(!compact && linkedRecordChipSx),
    },
  } as const;
  return linkToRecord ? (
    <RouterChip
      {...chipProps}
      clickable
      icon={<NewTabIcon size={smallChipIconSize} />}
      params={{ recordId }}
      to="/records/$recordId"
      {...relatedRecordLinkProps}
    />
  ) : (
    <Chip {...chipProps} />
  );
};
