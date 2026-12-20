import { useTranslation } from 'react-i18next';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { SectionPaper } from '../../components/SectionPaper';
import { ExplorerIcon } from '../../components/systemIcons';
import { RecordBlueprintSelect } from '../records/components/RecordBlueprintSelect';

/**
 * Asks which blueprint's records to import when the page is opened without
 * one, such as from a typed address or the command palette.
 */
export const RecordImportBlueprintPage = ({
  onChoose,
}: {
  onChoose: (blueprint: string) => void;
}) => {
  const { t } = useTranslation();
  return (
    <PageContainer>
      <PageHeader
        description={t('recordImports.description')}
        icon={ExplorerIcon}
        title={t('recordImports.chooseTitle')}
      />
      <SectionPaper>
        <RecordBlueprintSelect
          onChange={(code) => {
            if (code) onChoose(code);
          }}
          value=""
        />
      </SectionPaper>
    </PageContainer>
  );
};
