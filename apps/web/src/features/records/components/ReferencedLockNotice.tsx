import { Alert } from '@mui/material';
import { useTranslation } from 'react-i18next';
import type { Attribute } from '../api';
import { attributeLabel } from '../recordDisplay';

/**
 * Explains why `lock_when_referenced` fields are shown read-only: other
 * records link to this one, so the server refuses changes to them.
 */
export const ReferencedLockNotice = ({
  attributes,
  locked,
}: {
  /** Attributes shown on the record, to name the locked fields. */
  attributes: readonly Attribute[];
  /** Codes of the attributes the links lock. */
  locked: ReadonlySet<string>;
}) => {
  const { t, i18n } = useTranslation();
  const fields = attributes
    .filter((attribute) => locked.has(attribute.code))
    .map(attributeLabel);
  if (fields.length === 0) return null;
  return (
    <Alert severity="info" sx={{ mb: 2 }}>
      {t('records.referencedLock', {
        fields: new Intl.ListFormat(i18n.language, {
          type: 'conjunction',
        }).format(fields),
      })}
    </Alert>
  );
};
