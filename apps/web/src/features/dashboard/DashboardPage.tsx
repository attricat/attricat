import { useQuery } from '@tanstack/react-query';
import { Trans, useTranslation } from 'react-i18next';
import { DocumentationButton } from '../../components/DocumentationButton';
import { navigationRoutes } from '../../components/navigation';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { personName } from '../../components/personName';
import { RouterLink } from '../../components/RouterLink';
import { DashboardIcon } from '../../components/systemIcons';
import { useTimeZone } from '../../time/useInstantFormat';
import { sessionOptions } from '../auth/queryOptions';
import { dayPeriod } from './greeting';
import { ShortcutsSection } from './ShortcutsSection';

/** Starting points in the workspace; each kind is a section of its own. */
export const DashboardPage = () => {
  const { t } = useTranslation();
  const session = useQuery(sessionOptions());
  const timeZone = useTimeZone();
  const greeting = t(`dashboard.greeting.${dayPeriod(new Date(), timeZone)}`);
  // Members without a display name are known by their email.
  const name = personName(session.data?.display_name, session.data?.email);
  return (
    <PageContainer>
      <PageHeader
        actions={<DocumentationButton />}
        eyebrow={session.data?.workspace_name || undefined}
        icon={DashboardIcon}
        title={t('dashboard.title')}
        description={
          name ? (
            <Trans
              components={{
                profile: <RouterLink to={navigationRoutes.profile} />,
              }}
              i18nKey="dashboard.welcomeNamed"
              t={t}
              values={{ greeting, name }}
            />
          ) : (
            t('dashboard.welcome', { greeting })
          )
        }
      />
      <ShortcutsSection />
    </PageContainer>
  );
};
