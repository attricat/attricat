import { Box } from '@mui/material';
import { PencilIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { smallIconSize } from '../../../components/iconSizes';
import { LabeledIconButton } from '../../../components/LabeledIconButton';
import type { Attribute } from '../api';
import { attributeLabel } from '../recordDisplay';
import { outlinedInputPadding } from './recordFieldRowLayout';

/**
 * Keeps the edit button within a line of the value, so the field's height
 * matches its editor's.
 */
const editButtonPadding = 0.25;

/**
 * An editable field of a record row shown as its value until the user asks
 * to edit it. The value takes the editor's place and size: clicking it
 * anywhere but on a link opens the editor, and pointing at it shows the
 * editor's outline. The edit button is the way in from the keyboard; it
 * shows on hover or focus.
 */
export const FieldValueAtRest = ({
  attribute,
  onEdit,
  children,
}: {
  attribute: Attribute;
  onEdit: () => void;
  children: ReactNode;
}) => {
  const { t } = useTranslation();
  return (
    <Box
      data-field-at-rest
      onClick={(event) => {
        // A link in the value opens what it points to instead.
        if (!(event.target as Element).closest('a, button')) onEdit();
      }}
      sx={{
        alignItems: 'flex-start',
        border: 1,
        borderColor: 'transparent',
        borderRadius: 1,
        cursor: 'text',
        display: 'flex',
        gap: 0.5,
        // The border takes a pixel of the input's padding.
        px: `${outlinedInputPadding.inline - 1}px`,
        py: `${outlinedInputPadding.block - 1}px`,
        '&:hover': { borderColor: 'divider' },
        '& [data-edit-button]': { opacity: 0 },
        '&:hover [data-edit-button], & [data-edit-button]:focus-visible': {
          opacity: 1,
        },
      }}
    >
      <Box sx={{ flex: 1, minWidth: 0 }}>{children}</Box>
      <LabeledIconButton
        data-edit-button
        label={t('records.editField', { field: attributeLabel(attribute) })}
        onClick={onEdit}
        size="small"
        sx={{ my: -editButtonPadding, p: editButtonPadding }}
      >
        <PencilIcon size={smallIconSize} />
      </LabeledIconButton>
    </Box>
  );
};
