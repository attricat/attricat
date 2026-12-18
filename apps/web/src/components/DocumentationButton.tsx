import { Button } from '@mui/material';
import { useTranslation } from 'react-i18next';
import {
  useDocumentationUrl,
  type DocumentationPage,
} from '../app/documentation';
import { NewTabIcon } from './NewTabIcon';
import { DocumentationIcon } from './systemIcons';

/** Opens a documentation page, the home page by default, in a new tab. */
export const DocumentationButton = ({
  page = 'home',
}: {
  page?: DocumentationPage;
}) => {
  const { t } = useTranslation();
  const documentationUrl = useDocumentationUrl();
  return (
    <Button
      endIcon={<NewTabIcon />}
      href={documentationUrl(page)}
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
