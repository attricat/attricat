import { Chip } from '@mui/material';
import { ActionMenuItem } from '../../../components/ActionMenuItem';
import { CodeIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../../components/iconSizes';
import { useShowInYaml, type DefinitionPath } from './showInYamlContext';

/**
 * Opens YAML at the item at `path`, from the item's action menu; nothing
 * where the editor cannot switch there. `onClose` closes the menu first.
 */
export const SeeInYamlMenuItem = ({
  onClose,
  path,
}: {
  onClose: () => void;
  path: DefinitionPath;
}) => {
  const { t } = useTranslation();
  const showInYaml = useShowInYaml();
  if (!showInYaml) return null;
  return (
    <ActionMenuItem
      icon={CodeIcon}
      onClick={() => {
        onClose();
        showInYaml(path);
      }}
    >
      {t('blueprintVisual.seeInYaml')}
    </ActionMenuItem>
  );
};

/**
 * Marks settings only YAML edits, and opens YAML at the mapping at `path`
 * when the editor can switch there.
 */
export const SeeInYamlChip = ({ path }: { path: DefinitionPath }) => {
  const { t } = useTranslation();
  const showInYaml = useShowInYaml();
  return (
    <Chip
      icon={<CodeIcon aria-hidden size={compactIconSize} />}
      label={t('blueprintVisual.seeInYaml')}
      onClick={showInYaml ? () => showInYaml(path) : undefined}
      size="small"
      variant="outlined"
    />
  );
};
