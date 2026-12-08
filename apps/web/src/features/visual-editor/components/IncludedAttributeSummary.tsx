import { Stack } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { Detail, DetailList } from '../../../components/DetailList';
import { RouterLink } from '../../../components/RouterLink';
import { attributeLabel } from '../../records/recordDisplay';
import { fieldKindLabelKey } from '../fieldKindIcons';
import { useIncludedAttribute } from '../includedAttribute';
import type { VisualAttribute } from '../visualModel';

/**
 * What an attribute selected from a mixin is, read-only: the mixin defines
 * it, and the link leads to it there.
 */
export const IncludedAttributeSummary = ({
  attribute,
  definition,
}: {
  attribute: VisualAttribute;
  definition: string;
}) => {
  const { t } = useTranslation();
  const included = useIncludedAttribute(definition, attribute.from);
  const defined = included?.attribute;
  const where = included && (
    <>
      {included.mixinName} · {included.code}
    </>
  );
  return (
    <Stack spacing={2} sx={{ pt: 1 }}>
      <DetailList>
        <Detail label={t('blueprintVisual.settings.label')}>
          {defined ? attributeLabel(defined) : attribute.code}
        </Detail>
        <Detail label={t('blueprintVisual.settings.code')} mono>
          {attribute.code}
        </Detail>
        {defined && (
          <Detail label={t('blueprintVisual.settings.kind')}>
            {t(fieldKindLabelKey(defined.kind))}
          </Detail>
        )}
        {defined?.description && (
          <Detail label={t('blueprintVisual.settings.description')}>
            {defined.description}
          </Detail>
        )}
        <Detail label={t('blueprintVisual.settings.definedIn')}>
          {included?.blueprintId ? (
            <RouterLink
              params={{ blueprintId: included.blueprintId }}
              search={{ attribute: included.code }}
              to="/manage/blueprints/$blueprintId"
              underline="hover"
            >
              {where}
            </RouterLink>
          ) : (
            (where ?? attribute.from)
          )}
        </Detail>
      </DetailList>
    </Stack>
  );
};
