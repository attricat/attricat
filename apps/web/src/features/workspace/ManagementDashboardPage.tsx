import { createElement } from 'react';
import { Box, Paper, Stack, Typography, useTheme } from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { Link } from '@tanstack/react-router';
import { useTranslation } from 'react-i18next';
import { DocumentationButton } from '../../components/DocumentationButton';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { getVisibleManagementNavigationItems } from '../../components/navigation';
import { ManagementIcon } from '../../components/systemIcons';
import { sessionOptions } from '../auth/queryOptions';
import { ManagementAttention } from '../management-dashboard/ManagementAttention';

export const ManagementDashboardPage = () => {
  const { t } = useTranslation();
  const theme = useTheme();
  const session = useQuery(sessionOptions());
  const dashboardItems = getVisibleManagementNavigationItems(
    session.data?.capabilities,
  );

  return (
    <PageContainer>
      <PageHeader
        actions={<DocumentationButton />}
        description={t('management.dashboardDescription')}
        icon={ManagementIcon}
        title={t('management.dashboardTitle')}
      />
      <ManagementAttention />
      <Box
        sx={{
          display: 'grid',
          gap: 2,
          gridTemplateColumns: { sm: 'repeat(2, minmax(0, 1fr))' },
          mt: 3,
        }}
      >
        {dashboardItems.map((item) => (
          <Link
            key={item.to}
            style={{ color: 'inherit', textDecoration: 'none' }}
            to={item.to}
          >
            <Paper
              sx={{
                height: '100%',
                p: 3,
                transition: theme.transitions.create(
                  ['box-shadow', 'transform'],
                  {
                    duration: theme.transitions.duration.shortest,
                  },
                ),
                '&:hover': { boxShadow: 4, transform: 'translateY(-2px)' },
              }}
            >
              <Stack spacing={1.5}>
                {createElement(item.icon, {
                  color: theme.palette.primary.main,
                })}
                <Typography component="h2" variant="h6">
                  {t(item.labelKey)}
                </Typography>
                <Typography color="textSecondary">
                  {t(item.descriptionKey)}
                </Typography>
              </Stack>
            </Paper>
          </Link>
        ))}
      </Box>
    </PageContainer>
  );
};
