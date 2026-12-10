import { Box, Stack, Typography } from '@mui/material';
import { PencilIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { smallIconSize } from '../../../components/iconSizes';
import type { Attribute } from '../api';
import { attributeLabel } from '../recordDisplay';
import { outlinedInputPadding } from './recordFieldRowLayout';
import { LabeledIconButton } from '../../../components/LabeledIconButton';

/** Keeps the edit button within a line of the value, so the field's height
 * matches its editor's. */
const rowEditButtonPadding = 0.25;

/**
 * An editable field shown as its value, with a button that opens its editor.
 * The label matches a read-only field's so the layout does not change.
 *
 * Without its own label, in a row that labels it, the value takes the
 * editor's place and size: clicking it anywhere but on a link opens the
 * editor, and the edit button stays for the keyboard, shown on hover or
 * focus.
 */
export const FieldValueAtRest = ({
  attribute,
  labelHidden,
  onEdit,
  required,
  children,
}: {
  attribute: Attribute;
  /** Shows only the value and its edit button, where a row labels it. */
  labelHidden?: boolean;
  onEdit: () => void;
  /** Marks the label like a required editor's. */
  required?: boolean;
  children: ReactNode;
}) => {
  const { t } = useTranslation();
  const label = attributeLabel(attribute);
  const editLabel = t('records.editField', { field: label });
  const editButton = (
    <LabeledIconButton label={editLabel} onClick={onEdit} size="small">
      <PencilIcon size={smallIconSize} />
    </LabeledIconButton>
  );
  if (labelHidden)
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
          label={editLabel}
          onClick={onEdit}
          size="small"
          sx={{ my: -rowEditButtonPadding, p: rowEditButtonPadding }}
        >
          <PencilIcon size={smallIconSize} />
        </LabeledIconButton>
      </Box>
    );
  return (
    <Stack spacing={0.5}>
      <Box sx={{ alignItems: 'center', display: 'flex', gap: 0.5 }}>
        <Typography
          sx={{ color: 'text.secondary', fontWeight: 'fontWeightBold' }}
          variant="body2"
        >
          {label}
          {required && <span aria-hidden="true"> *</span>}
        </Typography>
        {editButton}
      </Box>
      {children}
    </Stack>
  );
};
