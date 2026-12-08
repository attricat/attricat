import { Stack, Typography } from '@mui/material';
import type { ReactNode } from 'react';
import { monoFontFamily } from '../../../app/theme';
import { useTranslation } from 'react-i18next';
import { Detail, DetailList } from '../../../components/DetailList';
import { RouterLink } from '../../../components/RouterLink';
import { attributeLabel } from '../../records/recordDisplay';
import { fieldKindLabelKey } from '../fieldKindIcons';
import { useIncludedAttribute } from '../includedAttribute';
import type { VisualAttribute } from '../visualModel';

/** A value the mixin defines, set apart as code. */
const MixinValue = ({ children }: { children: ReactNode }) => (
  <Typography
    component="code"
    sx={{
      bgcolor: 'action.hover',
      borderRadius: 0.5,
      fontFamily: monoFontFamily,
      px: 0.75,
      py: 0.25,
    }}
    variant="body2"
  >
    {children}
  </Typography>
);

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
      {included.version === undefined
        ? included.mixinName
        : t('blueprintVisual.settings.mixinVersion', {
            mixin: included.mixinName,
            version: included.version,
          })}{' '}
      · {included.code}
    </>
  );
  return (
    <Stack spacing={2} sx={{ pt: 1 }}>
      <DetailList>
        <Detail label={t('blueprintVisual.settings.label')}>
          <MixinValue>
            {defined ? attributeLabel(defined) : attribute.code}
          </MixinValue>
        </Detail>
        <Detail label={t('blueprintVisual.settings.code')}>
          <MixinValue>{attribute.code}</MixinValue>
        </Detail>
        {defined && (
          <Detail label={t('blueprintVisual.settings.kind')}>
            <MixinValue>{t(fieldKindLabelKey(defined.kind))}</MixinValue>
          </Detail>
        )}
        {defined?.description && (
          <Detail label={t('blueprintVisual.settings.description')}>
            <MixinValue>{defined.description}</MixinValue>
          </Detail>
        )}
        <Detail label={t('blueprintVisual.settings.definedIn')}>
          {included?.blueprintId ? (
            <RouterLink
              params={{ blueprintId: included.blueprintId }}
              search={{ attribute: included.code, version: included.version }}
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
