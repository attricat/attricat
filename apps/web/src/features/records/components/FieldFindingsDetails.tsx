import { FindingSeverityChip } from '../../rules/FindingSeverityChip';
import { Stack, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { findingMessage } from '../../rules/findingMessage';
import type { Attribute } from '../api';
import {
  fieldFindingsStatuses,
  useFieldDiagnostics,
  useFieldFindings,
} from '../fieldDiagnostics';
import { errorMessage } from '../../../api/errors';
import { FieldDiagnosticSection } from './FieldDiagnosticSection';

/** The field's data quality findings, or why they are not shown. */
export const FieldFindingsDetails = ({
  attribute,
}: {
  attribute: Attribute;
}) => {
  const { t } = useTranslation();
  const diagnostics = useFieldDiagnostics();
  const findings = useFieldFindings(attribute.code);
  if (!diagnostics) return null;
  return (
    <>
      {diagnostics.findingsStatus === fieldFindingsStatuses.loading && (
        <FieldDiagnosticSection title={t('records.fieldDiagnostics.findings')}>
          <Typography color="textSecondary" variant="body2">
            {t('records.fieldDiagnostics.loadingFindings')}
          </Typography>
        </FieldDiagnosticSection>
      )}
      {diagnostics.findingsStatus === fieldFindingsStatuses.failed && (
        <FieldDiagnosticSection title={t('records.fieldDiagnostics.findings')}>
          <Typography color="error" role="alert" variant="body2">
            {t('records.fieldDiagnostics.couldNotLoadFindings', {
              message: errorMessage(diagnostics.findingsError) ?? '',
            })}
          </Typography>
        </FieldDiagnosticSection>
      )}
      {findings && (
        <FieldDiagnosticSection title={t('records.fieldDiagnostics.findings')}>
          {findings.length === 0 ? (
            <Typography color="textSecondary" variant="body2">
              {t('records.fieldDiagnostics.noFindings')}
            </Typography>
          ) : (
            <Stack component="ul" spacing={1} sx={{ m: 0, p: 0 }}>
              {findings.map((finding) => (
                <Stack
                  component="li"
                  direction="row"
                  key={finding.id}
                  spacing={1}
                  sx={{ alignItems: 'flex-start', listStyle: 'none' }}
                >
                  <FindingSeverityChip severity={finding.severity} />
                  <Typography variant="body2">
                    {findingMessage(
                      finding.message,
                      diagnostics.attributes ?? [attribute],
                    )}
                  </Typography>
                </Stack>
              ))}
            </Stack>
          )}
        </FieldDiagnosticSection>
      )}
    </>
  );
};
