import { Button } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { useDocumentationUrl } from '../app/documentation';
import { NewTabIcon } from './NewTabIcon';
import { DocumentationIcon } from './systemIcons';

/** Opens the documentation's home page in a new tab. */
export const DocumentationButton = () => {
  const { t } = useTranslation();
  const documentationUrl = useDocumentationUrl();
  return (
    <Button
      endIcon={<NewTabIcon />}
      href={documentationUrl('home')}
      rel="noopener noreferrer"
      startIcon={<DocumentationIcon />}
      sx={{ whiteSpace: 'nowrap' }}
      target="_blank"
      variant="outlined"
    >
      {t('navigation.documentation')}
    </Button>
  );
};
