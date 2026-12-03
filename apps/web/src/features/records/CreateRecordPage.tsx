import { navigationRoutes } from '../../components/navigation';
import { useQuery } from '@tanstack/react-query';
import { Button } from '@mui/material';
import { useMemo } from 'react';
import { useCanGoBack, useNavigate, useRouter } from '@tanstack/react-router';
import { useTranslation } from 'react-i18next';
import { useToast } from '../../components/useToast';
import { RecordCreateForm } from './components/RecordCreateForm';
import { RecordPage } from './components/RecordPage';
import { blueprintByCodeOptions } from './queryOptions';
import { RELATIONSHIP_ID_JOINER, relationshipPickerModes } from './constants';
import { addPickerCreatedRecord } from '../explorer/relationshipPickerStorage';

export const CreateRecordPage = ({
  search,
}: {
  search: {
    blueprint?: string;
    locked?: boolean;
    relationshipPicker?: string;
    relationshipPickerMode?: (typeof relationshipPickerModes)[keyof typeof relationshipPickerModes];
    values?: Record<string, string[]>;
  };
}) => {
  const { t } = useTranslation();
  const navigate = useNavigate({ from: '/records/new' });
  const router = useRouter();
  const canGoBack = useCanGoBack();
  const { show } = useToast();
  // The chosen blueprint lives in the URL so a refresh reloads the same form
  // and can offer its saved draft.
  const blueprintCode = search.blueprint;
  // Opened from a relationship picker's Explorer tab: the new record is
  // selected there, and the form starts from the picker's facet values.
  const pickerToken = search.relationshipPicker;
  const initialValues = useMemo(
    () =>
      Object.fromEntries(
        Object.entries(search.values ?? {}).map(([code, ids]) => [
          code,
          ids.join(RELATIONSHIP_ID_JOINER),
        ]),
      ),
    [search.values],
  );
  // The page heading names the blueprint; the form shares this query.
  const blueprint = useQuery({
    ...blueprintByCodeOptions(blueprintCode ?? ''),
    enabled: Boolean(blueprintCode),
  });
  const returnToPicker = () => {
    if (canGoBack) {
      router.history.back();
      return;
    }
    void navigate({
      to: navigationRoutes.explore,
      search: {
        blueprint: blueprintCode,
        locked: true,
        relationshipPicker: pickerToken,
        relationshipPickerMode:
          search.relationshipPickerMode ?? relationshipPickerModes.many,
      },
    });
  };
  return (
    <RecordPage
      blueprint={blueprint.data?.blueprint}
      fullWidth
      title={t('records.createRecord')}
    >
      <RecordCreateForm
        addAnotherLabel={t('records.createAndAddAnother')}
        blueprintCode={blueprintCode}
        guardUnsavedChanges
        initialValues={initialValues}
        keepDraft
        lockedBlueprint={search.locked}
        onBlueprintCodeChange={(code) =>
          void navigate({
            replace: true,
            search: { ...search, blueprint: code },
          })
        }
        onCancel={() =>
          pickerToken
            ? returnToPicker()
            : canGoBack
              ? router.history.back()
              : void navigate({ to: navigationRoutes.explore })
        }
        onCreated={(record, { addAnother }) => {
          if (pickerToken) {
            addPickerCreatedRecord(pickerToken, record.id);
            show({
              message: t('records.recordCreatedForPicker'),
              severity: 'success',
            });
            if (!addAnother) returnToPicker();
            return;
          }
          const openRecord = () =>
            void navigate({
              to: '/records/$recordId',
              params: { recordId: record.id },
            });
          if (!addAnother) {
            show({ message: t('records.recordCreated'), severity: 'success' });
            openRecord();
            return;
          }
          show({
            action: (
              <Button color="inherit" onClick={openRecord} size="small">
                {t('records.openRecord')}
              </Button>
            ),
            message: t('records.recordCreated'),
            severity: 'success',
          });
        }}
      />
    </RecordPage>
  );
};
