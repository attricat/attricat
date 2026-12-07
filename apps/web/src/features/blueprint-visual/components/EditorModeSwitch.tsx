import { ToggleButton, ToggleButtonGroup } from '@mui/material';
import { CodeIcon, LayoutListIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../../components/iconSizes';
import { editorModes, type EditorMode } from '../editorModes';

/** Switches the blueprint editor between the visual editor and YAML. */
export const EditorModeSwitch = ({
  mode,
  onChange,
}: {
  mode: EditorMode;
  onChange: (mode: EditorMode) => void;
}) => {
  const { t } = useTranslation();
  return (
    <ToggleButtonGroup
      aria-label={t('blueprintVisual.mode.label')}
      exclusive
      onChange={(_, next: EditorMode | null) => {
        if (next) onChange(next);
      }}
      size="small"
      value={mode}
    >
      <ToggleButton sx={{ gap: 1 }} value={editorModes.visual}>
        <LayoutListIcon aria-hidden size={compactIconSize} />
        {t('blueprintVisual.mode.visual')}
      </ToggleButton>
      <ToggleButton sx={{ gap: 1 }} value={editorModes.yaml}>
        <CodeIcon aria-hidden size={compactIconSize} />
        {t('blueprintVisual.mode.yaml')}
      </ToggleButton>
    </ToggleButtonGroup>
  );
};
