import { Alert, Box, Button, Paper, Typography } from '@mui/material';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { definitionEditorHeight, definitionSplitBreakpoint } from './constants';
import {
  DefinitionCursorContext,
  DefinitionDeselectContext,
  DefinitionRevealContext,
  type RevealDefinition,
} from './definitionReveal';
import { checkStatuses, type DefinitionCheck } from './useDefinitionCheck';

/**
 * The live preview beside a definition editor: the server check's error,
 * and `children` rendered from the last definition that passed it.
 */
export const DefinitionPreviewPanel = ({
  check,
  children,
  cursor,
  deselect,
  errorAction,
  hidden,
  reveal,
}: {
  check: DefinitionCheck<unknown>;
  /** Renders the last valid definition; omitted until one exists. */
  children: ReactNode;
  /** Where the editor's cursor is, for a preview that follows it. */
  cursor?: number;
  /** Lets go of what `reveal` selected, when the preview deselects it. */
  deselect?: RevealDefinition;
  /** Leads from the check's error to where it is, such as a line. */
  errorAction?: { label: string; onClick: () => void };
  hidden: boolean;
  /** Leads from what the preview renders to its declaration. */
  reveal?: RevealDefinition;
}) => {
  const { t } = useTranslation();
  return (
    <Paper
      // The editor's toolbar names it, so it needs no heading of its own.
      aria-label={t('definitionEditor.preview.title')}
      hidden={hidden}
      component="section"
      sx={{
        maxHeight: { [definitionSplitBreakpoint]: definitionEditorHeight },
        overflow: 'auto',
        p: 2,
      }}
      variant="outlined"
    >
      {check.error && (
        <Alert severity="error" sx={{ mt: 1 }}>
          {check.error}
          {errorAction && (
            <Box sx={{ mt: 1 }}>
              <Button
                color="inherit"
                onClick={errorAction.onClick}
                size="small"
                variant="outlined"
              >
                {errorAction.label}
              </Button>
            </Box>
          )}
        </Alert>
      )}
      {check.result === undefined ? (
        <Typography color="textSecondary" sx={{ mt: 1 }} variant="body2">
          {check.status === checkStatuses.checking
            ? t('definitionEditor.preview.checking')
            : t('definitionEditor.preview.empty')}
        </Typography>
      ) : (
        <>
          {check.stale && check.status === checkStatuses.invalid && (
            <Typography color="textSecondary" sx={{ mt: 1 }} variant="body2">
              {t('definitionEditor.preview.stale')}
            </Typography>
          )}
          <DefinitionRevealContext value={reveal ?? null}>
            <DefinitionDeselectContext value={deselect ?? null}>
              <DefinitionCursorContext value={cursor}>
                {children}
              </DefinitionCursorContext>
            </DefinitionDeselectContext>
          </DefinitionRevealContext>
        </>
      )}
    </Paper>
  );
};
