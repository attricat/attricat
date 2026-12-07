import {
  useMutation,
  useQuery,
  useQueryClient,
  type UseQueryResult,
} from '@tanstack/react-query';
import { useMemo } from 'react';
import { withUnusedCode } from '../definition-editor/unusedCode';
import type { DefinitionTemplate } from '../definition-editor/DefinitionTemplateDialog';
import { useNavigate } from '@tanstack/react-router';
import { Alert } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import {
  createReusableAttribute,
  createReusableAttributeRevision,
  validateReusableAttribute,
} from './api';
import { definitionKinds } from '../definition-editor/constants';
import { DefinitionWorkspace } from '../definition-editor/DefinitionWorkspace';
import { useDefinitionCheck } from '../definition-editor/useDefinitionCheck';
import { draftEditors } from '../drafts/constants';
import { reusableAttributeQueryKeys } from './queryKeys';
import { latestReusableAttributeRevisions } from './latestRevisions';
import { ReusableAttributePreview } from './ReusableAttributePreview';
import { reusableAttributeTemplates } from './templates';
import { ReusableAttributeIcon } from '../../components/systemIcons';
import { lexiconText } from '../lexicon/lexicon';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { useDefinitionEditor } from '../definition-editor/useDefinitionEditor';
import {
  DefinitionEditorActions,
  DefinitionSaveHint,
  DefinitionTemplatesButton,
} from '../definition-editor/DefinitionEditorControls';
import { reusableAttributeListOptions } from './queryOptions';
import type { ReusableAttribute } from './schemas';
import { LoadingState } from '../../components/LoadingState';
import { EditorModeSwitch } from '../blueprint-visual/components/EditorModeSwitch';
import { VisualDefinitionWorkspace } from '../blueprint-visual/components/VisualDefinitionWorkspace';
import { editorModes } from '../blueprint-visual/editorModes';
import { useEditorMode } from '../blueprint-visual/useEditorMode';
import { ReusableAttributeVisualEditor } from './ReusableAttributeVisualEditor';

export const ReusableAttributeEditorPage = ({
  definitionId,
}: {
  definitionId?: string;
}) => {
  const { t } = useTranslation();
  const attributes = useQuery(reusableAttributeListOptions(true));
  // A new attribute's template gets a code no attribute uses yet, so the
  // editor waits for the codes before it starts from a template.
  const templates = useMemo(() => {
    const taken = new Set(attributes.data?.map((item) => item.code));
    return reusableAttributeTemplates.map((template) => ({
      ...template,
      definition: withUnusedCode(template.definition, taken),
    }));
  }, [attributes.data]);
  if (attributes.isPending)
    return (
      <PageContainer>
        <LoadingState>{t('reusableAttributes.editor.loading')}</LoadingState>
      </PageContainer>
    );
  return (
    <ReusableAttributeEditor
      attributes={attributes}
      definitionId={definitionId}
      templates={templates}
    />
  );
};

const ReusableAttributeEditor = ({
  attributes,
  definitionId,
  templates,
}: {
  attributes: UseQueryResult<ReusableAttribute[]>;
  definitionId?: string;
  templates: readonly DefinitionTemplate[];
}) => {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const latest = latestReusableAttributeRevisions(attributes.data ?? []);
  const attribute = latest.find((item) => item.definition_id === definitionId);
  const takenCodes = new Set(
    latest
      .filter((item) => item.definition_id !== definitionId)
      .map((item) => item.code),
  );
  const [mode, setMode] = useEditorMode();
  const leaveEditor = () => navigate({ to: '/manage/reusable-attributes' });
  const editor = useDefinitionEditor({
    draftEditor: definitionId
      ? draftEditors.reusableAttributeRevision
      : draftEditors.reusableAttributeCreate,
    draftResource: definitionId ? [definitionId] : [],
    onLeave: leaveEditor,
    ready: !definitionId || Boolean(attribute),
    source: attribute?.definition,
    templates,
  });
  const { definition, isDirty } = editor;
  const save = useMutation({
    mutationFn: (submittedDefinition: string) =>
      attribute
        ? createReusableAttributeRevision(attribute.definition_id, {
            definition: submittedDefinition,
          })
        : createReusableAttribute({ definition: submittedDefinition }),
    onSuccess: async () => {
      editor.clearDraft();
      await queryClient.invalidateQueries({
        queryKey: reusableAttributeQueryKeys.root(),
      });
      navigate({ to: '/manage/reusable-attributes' });
    },
  });
  const canSave = !save.isPending && (!definitionId || isDirty);
  const saveDefinition = () => {
    if (canSave) save.mutate(definition);
  };
  const check = useDefinitionCheck({
    definition,
    kind: definitionKinds.reusableAttribute,
    resourceId: attribute?.definition_id,
    validate: (value, id, signal) =>
      validateReusableAttribute({ definition: value }, id, signal),
  });

  const preview = check.result && (
    <ReusableAttributePreview
      key={check.result.value_type}
      reusable={check.result}
    />
  );
  const toolbar = (
    <>
      <EditorModeSwitch mode={mode} onChange={setMode} />
      {editor.creating && (
        <DefinitionTemplatesButton
          disabled={save.isPending}
          onClick={editor.openTemplates}
        />
      )}
    </>
  );

  if (definitionId && !attribute) {
    return (
      <PageContainer>
        {attributes.isError ? (
          <ApiErrorAlert error={attributes.error} />
        ) : (
          <Alert severity="error">
            {t('reusableAttributes.editor.notFound')}
          </Alert>
        )}
      </PageContainer>
    );
  }

  return (
    <PageContainer>
      <PageHeader
        description={t('reusableAttributes.editor.description')}
        icon={ReusableAttributeIcon}
        title={
          attribute
            ? t('reusableAttributes.editor.editTitle', {
                name: lexiconText(attribute.name),
              })
            : t('reusableAttributes.editor.newTitle')
        }
        actions={
          <DefinitionEditorActions
            canSave={canSave}
            isDirty={isDirty}
            isSaving={save.isPending}
            onCancel={editor.cancel}
            onSave={saveDefinition}
            saveLabel={
              attribute
                ? t('reusableAttributes.editor.saveRevision')
                : t('reusableAttributes.editor.createAttribute')
            }
          />
        }
      />
      <ApiErrorAlert error={save.error} sx={{ mt: 3 }} />
      {editor.dialogs}
      {mode === editorModes.visual ? (
        <VisualDefinitionWorkspace
          check={check}
          onSave={saveDefinition}
          onShowYaml={() => setMode(editorModes.yaml)}
          preview={preview}
          toolbar={toolbar}
        >
          <ReusableAttributeVisualEditor
            creating={editor.creating}
            definition={definition}
            onChange={editor.setDefinition}
            onShowYaml={() => setMode(editorModes.yaml)}
            readOnly={save.isPending}
            takenCodes={takenCodes}
          />
        </VisualDefinitionWorkspace>
      ) : (
        <DefinitionWorkspace
          check={check}
          kind={definitionKinds.reusableAttribute}
          onChange={editor.setDefinition}
          onSave={saveDefinition}
          preview={preview}
          readOnly={save.isPending}
          toolbar={toolbar}
          value={definition}
        />
      )}
      <DefinitionSaveHint unchanged={!editor.creating && !isDirty} />
    </PageContainer>
  );
};
