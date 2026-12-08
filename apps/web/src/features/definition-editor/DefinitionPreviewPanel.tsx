import { Alert, Box, Button, Paper, Typography } from '@mui/material';
import { useId, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { definitionEditorHeight, definitionSplitBreakpoint } from './constants';
import {
  DefinitionCursorContext,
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
  errorAction,
  hidden,
  reveal,
}: {
  check: DefinitionCheck<unknown>;
  /** Renders the last valid definition; omitted until one exists. */
  children: ReactNode;
  /** Where the editor's cursor is, for a preview that follows it. */
  cursor?: number;
  /** Leads from the check's error to where it is, such as a line. */
  errorAction?: { label: string; onClick: () => void };
  hidden: boolean;
  /** Leads from what the preview renders to its declaration. */
  reveal?: RevealDefinition;
}) => {
  const { t } = useTranslation();
  const headingId = useId();
  return (
    <Paper
      aria-labelledby={headingId}
      hidden={hidden}
      component="section"
      sx={{
        maxHeight: { [definitionSplitBreakpoint]: definitionEditorHeight },
        overflow: 'auto',
        p: 2,
      }}
      variant="outlined"
    >
      <Typography component="h2" id={headingId} variant="subtitle1">
        {t('definitionEditor.preview.title')}
      </Typography>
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
            <DefinitionCursorContext value={cursor}>
              {children}
            </DefinitionCursorContext>
          </DefinitionRevealContext>
        </>
      )}
    </Paper>
  );
};
