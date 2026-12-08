import { Button } from '@mui/material';
import { PanelRightCloseIcon, PanelRightOpenIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../components/iconSizes';

/** Shows or hides the preview beside a definition editor. */
export const DefinitionPreviewToggle = ({
  hidden,
  onToggle,
}: {
  hidden: boolean;
  onToggle: () => void;
}) => {
  const { t } = useTranslation();
  const Icon = hidden ? PanelRightOpenIcon : PanelRightCloseIcon;
  return (
    <Button
      onClick={onToggle}
      startIcon={<Icon aria-hidden size={compactIconSize} />}
      sx={{ whiteSpace: 'nowrap' }}
    >
      {hidden
        ? t('definitionEditor.layout.showPreview')
        : t('definitionEditor.layout.hidePreview')}
    </Button>
  );
};
