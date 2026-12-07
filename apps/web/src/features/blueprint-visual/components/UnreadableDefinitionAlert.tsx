import { Alert, Button } from '@mui/material';
import { CodeIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../../components/iconSizes';
import type { DefinitionParseError } from '../blueprintModel';

/** Why a visual editor cannot show a definition, with the way to YAML. */
export const UnreadableDefinitionAlert = ({
  error,
  onShowYaml,
  shapeMessage,
}: {
  error: DefinitionParseError;
  onShowYaml: () => void;
  /** What the definition must look like, for one that is valid YAML. */
  shapeMessage: string;
}) => {
  const { t } = useTranslation();
  return (
    <Alert
      action={
        <Button
          color="inherit"
          onClick={onShowYaml}
          size="small"
          startIcon={<CodeIcon aria-hidden size={compactIconSize} />}
          sx={{ whiteSpace: 'nowrap' }}
        >
          {t('blueprintVisual.unreadable.openYaml')}
        </Button>
      }
      severity="warning"
    >
      {error.error === 'syntax'
        ? t('blueprintVisual.unreadable.syntax', {
            line: error.line,
            message: error.message,
          })
        : shapeMessage}
    </Alert>
  );
};
