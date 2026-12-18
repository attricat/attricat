import { Alert, Box, Button, Typography } from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { Undo2Icon } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import ReactMarkdown from 'react-markdown';
import { Detail, DetailList } from '../../components/DetailList';
import { LoadingState } from '../../components/LoadingState';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { QueryErrorNotice } from '../../components/QueryErrorNotice';
import { SectionPaper } from '../../components/SectionPaper';
import { SolutionPackIcon } from '../../components/systemIcons';
import { Timestamp } from '../../time/Timestamp';
import {
  githubMarkdownPlugins,
  githubMarkdownStyles,
} from '../markdown/githubMarkdown';
import { applicationOptions } from './queryOptions';
import { UndoSolutionDialog } from './UndoSolutionDialog';

/** An installed pack: what is left to set up, its guide, and undoing it. */
export const InstalledSolutionPage = ({
  applicationId,
}: {
  applicationId: string;
}) => {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const query = useQuery(applicationOptions(applicationId));
  const [undoing, setUndoing] = useState(false);
  const application = query.data;
  const undone = application?.state === 'undone';
  const checklist = application?.setup_checklist?.items ?? [];
  return (
    <PageContainer maxWidth="md">
      <PageHeader
        actions={
          application &&
          !undone && (
            <Button
              onClick={() => setUndoing(true)}
              startIcon={<Undo2Icon />}
              variant="outlined"
            >
              {t('solutions.undo')}
            </Button>
          )
        }
        icon={SolutionPackIcon}
        title={application?.pack_name ?? t('solutions.title')}
      />
      <Box sx={{ mt: 3 }}>
        <QueryErrorNotice
          error={query.error}
          isRetrying={query.isFetching}
          onRetry={() => void query.refetch()}
        />
        {query.isPending && (
          <LoadingState delayed>{t('solutions.loading')}</LoadingState>
        )}
      </Box>
      {application && (
        <>
          {undone && (
            <Alert severity="info">{t('solutions.undoneTitle')}</Alert>
          )}
          {!undone && application.state !== 'completed' && (
            <Alert severity="warning">
              {t('solutions.incompleteDescription')}
            </Alert>
          )}
          <SectionPaper>
            <DetailList>
              <Detail label={t('solutions.version')} mono>
                {application.pack_version}
              </Detail>
              <Detail label={t('solutions.installedAt')}>
                <Timestamp
                  value={application.completed_at ?? application.started_at}
                />
              </Detail>
            </DetailList>
          </SectionPaper>
          {!undone && checklist.length > 0 && (
            <SectionPaper>
              <Typography component="h2" variant="h6">
                {t('solutions.nextSteps')}
              </Typography>
              <Box component="ol" sx={{ mb: 0, pl: 3 }}>
                {checklist.map((item) => (
                  <Box component="li" key={item.key} sx={{ mt: 1.5 }}>
                    <Typography component="h3" variant="subtitle1">
                      {item.title}
                    </Typography>
                    <Box sx={{ minWidth: 0, ...githubMarkdownStyles }}>
                      <ReactMarkdown remarkPlugins={githubMarkdownPlugins}>
                        {item.markdown}
                      </ReactMarkdown>
                    </Box>
                  </Box>
                ))}
              </Box>
            </SectionPaper>
          )}
          {application.readme_markdown && (
            <SectionPaper>
              <Box sx={{ minWidth: 0, ...githubMarkdownStyles }}>
                <ReactMarkdown remarkPlugins={githubMarkdownPlugins}>
                  {application.readme_markdown}
                </ReactMarkdown>
              </Box>
            </SectionPaper>
          )}
        </>
      )}
      {undoing && (
        <UndoSolutionDialog
          applicationId={applicationId}
          onClose={() => setUndoing(false)}
          onUndone={() => void navigate({ to: '/manage/solutions' })}
        />
      )}
    </PageContainer>
  );
};
