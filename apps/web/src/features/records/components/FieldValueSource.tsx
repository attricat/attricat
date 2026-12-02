import { Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import type { Attribute } from '../api';
import {
  attributeContextEditability,
  attributeContextFallbacks,
} from '../constants';
import { useFieldDiagnostics } from '../fieldDiagnostics';
import { defaultContextCode } from '../../contexts/constants';
import type { ResolvedValue } from '../../views/components/ValueField';
import { FieldDiagnosticSection } from './FieldDiagnosticSection';

const isEmptyValue = (value: unknown) =>
  value === undefined ||
  value === null ||
  value === '' ||
  (Array.isArray(value) && value.length === 0);

/** Where the shown value comes from and how the field treats contexts. */
export const FieldValueSource = ({
  attribute,
  resolved,
}: {
  attribute: Attribute;
  resolved?: ResolvedValue;
}) => {
  const { t } = useTranslation();
  const diagnostics = useFieldDiagnostics();
  if (!diagnostics) return null;
  const { contextCode } = diagnostics;
  const sourceContext = resolved?.source_context;
  const fallsBack =
    attribute.context_fallback !== attributeContextFallbacks.none;
  const editableEverywhere =
    attribute.context_editable !== attributeContextEditability.default;
  return (
    <FieldDiagnosticSection title={t('records.fieldDiagnostics.valueSource')}>
      {diagnostics.showsValues && (
        <Typography variant="body2">
          {isEmptyValue(resolved?.value)
            ? t('records.fieldDiagnostics.empty')
            : !sourceContext
              ? t('records.fieldDiagnostics.set')
              : sourceContext.code === contextCode
                ? sourceContext.code === defaultContextCode
                  ? t('records.fieldDiagnostics.setInDefaultContext')
                  : t('records.fieldDiagnostics.setInContext', {
                      context: sourceContext.code,
                    })
                : sourceContext.code === defaultContextCode
                  ? t('records.fieldDiagnostics.inheritedFromDefaultContext')
                  : t('records.fieldDiagnostics.inheritedFromContext', {
                      context: sourceContext.code,
                    })}
        </Typography>
      )}
      <Typography color="textSecondary" variant="body2">
        {fallsBack
          ? t('records.fieldDiagnostics.fallsBack')
          : t('records.fieldDiagnostics.noFallback')}{' '}
        {editableEverywhere
          ? t('records.fieldDiagnostics.editableEverywhere')
          : t('records.fieldDiagnostics.editableInDefault')}
      </Typography>
    </FieldDiagnosticSection>
  );
};
