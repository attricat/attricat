import { Chip, CircularProgress } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { captionIconSize } from '../../components/iconSizes';
import { checkStatuses, type DefinitionCheck } from './useDefinitionCheck';

/** Whether the definition passes the server's save check. */
export const DefinitionCheckChip = ({
  check,
  errorLine,
  onShowError,
}: {
  check: DefinitionCheck<unknown>;
  errorLine?: number;
  onShowError: () => void;
}) => {
  const { t } = useTranslation();
  switch (check.status) {
    case checkStatuses.idle:
      return null;
    case checkStatuses.checking:
      return (
        <Chip
          icon={<CircularProgress aria-hidden size={captionIconSize} />}
          label={t('definitionEditor.check.checking')}
          variant="outlined"
        />
      );
    case checkStatuses.valid:
      return (
        <Chip
          color="success"
          label={t('definitionEditor.check.valid')}
          variant="outlined"
        />
      );
    case checkStatuses.invalid:
      return (
        <Chip
          color="error"
          label={
            errorLine === undefined
              ? t('definitionEditor.check.invalid')
              : t('definitionEditor.check.invalidAtLine', { line: errorLine })
          }
          onClick={errorLine === undefined ? undefined : onShowError}
          variant="outlined"
        />
      );
  }
};
