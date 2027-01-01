import { Box, Stack } from '@mui/material';
import type { ReactNode } from 'react';
import { flushSync } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { useLatestCallback } from '../../../components/useLatestCallback';
import {
  definitionEditorHeight,
  definitionSplitBreakpoint,
} from '../../definition-editor/constants';
import { DefinitionCheckChip } from '../../definition-editor/DefinitionCheckChip';
import {
  definitionSplitGrid,
  useDefinitionLayout,
  type DefinitionLayoutState,
} from '../../definition-editor/definitionLayout';
import { DefinitionPreviewPanel } from '../../definition-editor/DefinitionPreviewPanel';
import { DefinitionPreviewToggle } from '../../definition-editor/DefinitionPreviewToggle';
import { DefinitionSplitHandle } from '../../definition-editor/DefinitionSplitHandle';
import type { RevealDefinition } from '../../definition-editor/definitionReveal';
import type { DefinitionCheck } from '../../definition-editor/useDefinitionCheck';

/**
 * A visual editor beside the same live preview and save check as the YAML
 * editor. Ctrl+S or Command+S saves here too.
 */
export const VisualDefinitionWorkspace = ({
  check,
  children,
  cursor,
  deselect,
  layout: sharedLayout,
  onSave,
  onShowYaml,
  preview,
  reveal,
  toolbar,
}: {
  check: DefinitionCheck<unknown>;
  /** The visual editor. */
  children: ReactNode;
  /** Where in the definition the visual editor is, for the preview. */
  cursor?: number;
  /** Lets go of what `reveal` selected in the visual editor. */
  deselect?: RevealDefinition;
  /** The layout of the editor this one switches with, to keep it. */
  layout?: DefinitionLayoutState;
  onSave: () => void;
  onShowYaml: () => void;
  preview: ReactNode;
  /** Shows what the preview points at in the visual editor. */
  reveal?: RevealDefinition;
  toolbar: ReactNode;
}) => {
  const { t } = useTranslation();
  const ownLayout = useDefinitionLayout();
  const layout = sharedLayout ?? ownLayout;
  const saveLatest = useLatestCallback(onSave);
  return (
    <Box
      onKeyDown={(event) => {
        if (
          event.key.toLowerCase() === 's' &&
          (event.ctrlKey || event.metaKey)
        ) {
          event.preventDefault();
          // A field that commits on blur does so first, and the save is the
          // one rendered with what it committed.
          flushSync(() => {
            if (document.activeElement instanceof HTMLElement)
              document.activeElement.blur();
          });
          saveLatest();
        }
      }}
      sx={{ mt: 3 }}
    >
      <Stack
        direction="row"
        spacing={1}
        sx={{ alignItems: 'center', flexWrap: 'wrap', mb: 1, rowGap: 1 }}
      >
        {toolbar}
        <Box sx={{ flexGrow: 1 }} />
        <DefinitionPreviewToggle
          hidden={layout.previewHidden}
          onToggle={layout.togglePreview}
        />
        <DefinitionCheckChip check={check} onShowError={onShowYaml} />
      </Stack>
      <Box sx={definitionSplitGrid(layout)}>
        {/* Each side scrolls on its own, so the preview stays in view. */}
        <Box
          sx={{
            maxHeight: { [definitionSplitBreakpoint]: definitionEditorHeight },
            overflowY: { [definitionSplitBreakpoint]: 'auto' },
            pr: { [definitionSplitBreakpoint]: 0.5 },
          }}
        >
          {children}
        </Box>
        {!layout.previewHidden && (
          <DefinitionSplitHandle
            editorShare={layout.editorShare}
            onCommit={layout.commitResize}
            onResize={layout.resize}
          />
        )}
        <DefinitionPreviewPanel
          check={check}
          cursor={cursor}
          deselect={deselect}
          errorAction={{
            label: t('blueprintVisual.showInYaml'),
            onClick: onShowYaml,
          }}
          hidden={layout.previewHidden}
          reveal={reveal}
        >
          {preview}
        </DefinitionPreviewPanel>
      </Box>
    </Box>
  );
};
