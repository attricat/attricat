import { Stack, Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { RouterLink } from '../../../components/RouterLink';
import {
  attributeEditorStates,
  fallbackEditorStates,
  type AttributeEditorDiagnosis,
} from '../../extensions/native/attributeEditorStatus';

/** Which extension editor a field names, and whether it draws the field. */
export const FieldEditorDiagnosis = ({
  diagnosis,
}: {
  diagnosis: AttributeEditorDiagnosis;
}) => {
  const { t } = useTranslation();
  const { contribution, reference } = diagnosis;
  const editorName = contribution
    ? t('records.fieldDiagnostics.editorName', {
        editor: contribution.title ?? contribution.id,
        extension: contribution.extension_name,
        id: reference.id,
        version: reference.version,
      })
    : t('records.fieldDiagnostics.editorReference', {
        id: reference.id,
        version: reference.version,
      });
  const explanation = {
    [attributeEditorStates.active]: t('records.fieldDiagnostics.editorActive'),
    [attributeEditorStates.starting]: t(
      'records.fieldDiagnostics.editorStarting',
    ),
    [attributeEditorStates.failed]: t('records.fieldDiagnostics.editorFailed', {
      reason: diagnosis.errorCode
        ? t(`extensions.native.errors.${diagnosis.errorCode}`, {
            extension: contribution?.extension_name ?? reference.id,
          })
        : '',
    }),
    [attributeEditorStates.unavailable]: t(
      'records.fieldDiagnostics.editorUnavailable',
    ),
    [attributeEditorStates.undeclared]: t(
      'records.fieldDiagnostics.editorUndeclared',
    ),
  }[diagnosis.state];
  return (
    <Stack spacing={0.5}>
      <Typography variant="body2">{editorName}</Typography>
      <Typography
        color={
          fallbackEditorStates.has(diagnosis.state)
            ? 'warning.main'
            : 'text.secondary'
        }
        variant="body2"
      >
        {explanation}
      </Typography>
      {contribution && (
        <RouterLink
          params={{ extensionId: contribution.extension_id }}
          to="/manage/extensions/$extensionId"
          variant="body2"
        >
          {t('records.fieldDiagnostics.openExtension')}
        </RouterLink>
      )}
    </Stack>
  );
};
