import { Box, Link, Stack, Typography, useTheme } from '@mui/material';
import { type ComponentType, useState } from 'react';
import colors from '../../../../design/tokens/colors.json';
import { useDocumentationUrl } from '../../../app/documentation';
import { signInHintsNamespace } from '../../../i18n/localeBackend';
import { NewTabIcon } from '../../../components/NewTabIcon';
import { ContextsDiagram } from './ContextsDiagram';
import { diagramWidth, gridStep } from './diagramLayout';
import { randomHint, type SignInHintId } from './hints';
import { PermissionsDiagram } from './PermissionsDiagram';
import { RevisionsDiagram } from './RevisionsDiagram';
import {
  GlobalDiagram,
  IncomingDiagram,
  RangesDiagram,
  RelationshipPathDiagram,
  WildcardDiagram,
  WordsDiagram,
} from './searchDiagrams';
import {
  ExtensionsDiagram,
  HistoryDiagram,
  PublishingDiagram,
  RulesDiagram,
  WorkflowsDiagram,
} from './stepDiagrams';
import { useHintTranslation } from './useHintTranslation';

const diagrams: Record<SignInHintId, ComponentType> = {
  contexts: ContextsDiagram,
  extensions: ExtensionsDiagram,
  global: GlobalDiagram,
  history: HistoryDiagram,
  incoming: IncomingDiagram,
  path: RelationshipPathDiagram,
  permissions: PermissionsDiagram,
  publishing: PublishingDiagram,
  ranges: RangesDiagram,
  revisions: RevisionsDiagram,
  rules: RulesDiagram,
  wildcard: WildcardDiagram,
  words: WordsDiagram,
  workflows: WorkflowsDiagram,
};

// Wider than a diagram's natural size, up to the point where its type would
// outgrow the page's.
const contentMaxWidth = diagramWidth * 1.15;

/**
 * One product hint beside the sign-in form, picked at random on each visit and
 * acted out by a diagram that plays once.
 */
const SignInHints = () => {
  const { i18n, t } = useHintTranslation();
  const line = colors[useTheme().palette.mode].border.subtle;
  const documentationUrl = useDocumentationUrl();
  const [hint] = useState(randomHint);
  const Diagram = diagrams[hint.id];
  // The strings failed to load, and raw keys would help nobody.
  if (!i18n.exists(`${hint.id}.title`, { ns: signInHintsNamespace }))
    return null;
  return (
    <Box
      aria-label={t('label')}
      component="section"
      sx={{ display: 'flex', flexDirection: 'column', height: '100%' }}
    >
      <Box
        sx={{
          // The grid that brand covers are drawn on.
          backgroundImage: `linear-gradient(${line} 1px, transparent 1px), linear-gradient(90deg, ${line} 1px, transparent 1px)`,
          backgroundSize: `${gridStep}px ${gridStep}px`,
          borderBottom: 1,
          borderBottomColor: 'divider',
          display: 'flex',
          flex: 1,
          justifyContent: 'center',
          minHeight: 0,
          p: 8,
        }}
      >
        <Box sx={{ maxWidth: contentMaxWidth, width: '100%' }}>
          <Diagram />
        </Box>
      </Box>
      <Box sx={{ display: 'flex', justifyContent: 'center', p: 8 }}>
        <Stack
          spacing={2}
          sx={{
            alignItems: 'flex-start',
            maxWidth: contentMaxWidth,
            width: '100%',
          }}
        >
          <Typography color="textSecondary" variant="overline">
            {t('label')}
          </Typography>
          <Typography component="h2" variant="h3">
            {t(`${hint.id}.title`)}
          </Typography>
          <Typography color="textSecondary">
            {t(`${hint.id}.description`)}
          </Typography>
          <Link
            href={documentationUrl(hint.page)}
            rel="noopener noreferrer"
            sx={{ alignItems: 'center', display: 'inline-flex', gap: 1.5 }}
            target="_blank"
            variant="body1"
          >
            {t(`${hint.id}.link`)}
            <NewTabIcon />
          </Link>
        </Stack>
      </Box>
    </Box>
  );
};

export default SignInHints;
