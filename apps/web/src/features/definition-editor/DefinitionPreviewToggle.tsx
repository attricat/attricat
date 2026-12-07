import { IconButton, Tooltip } from '@mui/material';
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
  const label = hidden
    ? t('definitionEditor.layout.showPreview')
    : t('definitionEditor.layout.hidePreview');
  return (
    <Tooltip title={label}>
      <IconButton aria-label={label} onClick={onToggle}>
        {hidden ? (
          <PanelRightOpenIcon aria-hidden size={compactIconSize} />
        ) : (
          <PanelRightCloseIcon aria-hidden size={compactIconSize} />
        )}
      </IconButton>
    </Tooltip>
  );
};
