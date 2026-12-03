import { useTranslation } from 'react-i18next';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { DashboardIcon } from '../../components/systemIcons';
import { ShortcutsSection } from './ShortcutsSection';

/** Starting points in the workspace; each kind is a section of its own. */
export const DashboardPage = () => {
  const { t } = useTranslation();
  return (
    <PageContainer>
      <PageHeader icon={DashboardIcon} title={t('dashboard.title')} />
      <ShortcutsSection />
    </PageContainer>
  );
};
