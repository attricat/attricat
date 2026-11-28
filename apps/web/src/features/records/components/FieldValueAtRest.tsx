import { Box, Stack, Typography } from '@mui/material';
import { PencilIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { smallIconSize } from '../../../components/iconSizes';
import type { Attribute } from '../api';
import { attributeLabel } from '../recordDisplay';
import { LabeledIconButton } from '../../../components/LabeledIconButton';

/**
 * An editable field shown as its value, with a button that opens its editor.
 * The label matches a read-only field's so the layout does not change.
 */
export const FieldValueAtRest = ({
  attribute,
  onEdit,
  required,
  children,
}: {
  attribute: Attribute;
  onEdit: () => void;
  /** Marks the label like a required editor's. */
  required?: boolean;
  children: ReactNode;
}) => {
  const { t } = useTranslation();
  const label = attributeLabel(attribute);
  const editLabel = t('records.editField', { field: label });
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
        <LabeledIconButton label={editLabel} onClick={onEdit} size="small">
          <PencilIcon size={smallIconSize} />
        </LabeledIconButton>
      </Box>
      {children}
    </Stack>
  );
};
