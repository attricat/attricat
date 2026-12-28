import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { Alert, Box, Button, Typography } from '@mui/material';
import { lazy, Suspense, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { z } from 'zod';
import type { ApiErrorCode } from '../../api/errors';
import { ApiRequestError } from '../../api/request';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { LoadingState } from '../../components/LoadingState';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { QueryErrorNotice } from '../../components/QueryErrorNotice';
import { RuleIcon } from '../../components/systemIcons';
import { blueprintKinds } from '../blueprints/constants';
import {
  blueprintCatalogueOptions,
  blueprintRevisionListOptions,
  blueprintRevisionOptions,
} from '../blueprints/queryOptions';
import { contextLabel } from '../contexts/defaultContext';
import { contextListOptions } from '../contexts/queryOptions';
import { referenceAttribute } from '../definition-editor/definitionReferences';
import { definitionKinds } from '../definition-editor/constants';
import {
  DefinitionEditorActions,
  DefinitionSaveHint,
  DefinitionTemplatesButton,
} from '../definition-editor/DefinitionEditorControls';
import { DefinitionWorkspace } from '../definition-editor/DefinitionWorkspace';
import { useDefinitionCheck } from '../definition-editor/useDefinitionCheck';
import { useDefinitionEditor } from '../definition-editor/useDefinitionEditor';
import { draftEditors } from '../drafts/constants';
import { lexiconText } from '../lexicon/lexicon';
import { createRule, updateRule, validateRule, type CreateRule } from './api';
import type { Rule } from './schemas';
import {
  RULE_DRY_RUN_REQUIRED,
  RULE_HAS_EXISTING_VIOLATIONS,
  ruleRoutes,
} from './constants';
import { ruleQueryKeys } from './queryKeys';
import { ruleOptions } from './queryOptions';
import { latestPublishedVersion } from './useFindingMessages';
import { RuleChangeDryRun } from './RuleChangeDryRun';
import { canAcceptExistingViolations, dryRunGateMessage } from './dryRunGate';
import { RulePreview } from './RulePreview';
import { RuleScopeFields, type RuleScope } from './RuleScopeFields';
import { ruleTemplates } from './templates';
import { SectionPaper } from '../../components/SectionPaper';
import { offeredBlueprints } from '../blueprints/archivedBlueprints';

const YamlDiffEditor = lazy(() =>
  import('../../components/YamlDiffEditor').then(({ YamlDiffEditor }) => ({
    default: YamlDiffEditor,
  })),
);
const noScope: RuleScope = { contextId: null };
const ruleScopeDraftSchema: z.ZodType<RuleScope> = z.object({
  blueprintId: z.string().optional(),
  contextId: z.string().nullable(),
});
/** Stands in for a blueprint or context name that is still loading. */
const loadingName = '…';

/** A save of a revision that is no longer the rule's current one. */
const STALE_RULE_CODE = 'stale_rule' satisfies ApiErrorCode;
/** Error codes of a save that an enforcing change's dry run resolves. */
const dryRunGateCodes: readonly string[] = [
  RULE_DRY_RUN_REQUIRED,
  RULE_HAS_EXISTING_VIOLATIONS,
];

/**
 * Writes a new rule for a chosen blueprint, or changes the definition of rule
 * `ruleId`, in the shared definition editor. A rule is checked against the
 * latest published revision of its blueprint.
 */
export const RuleEditorPage = ({ ruleId }: { ruleId?: string }) => {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const creating = ruleId === undefined;
  const rule = useQuery({
    ...ruleOptions(ruleId ?? ''),
    enabled: !creating,
  });
  // The revision being edited stays put while a draft is open, so a revision
  // saved elsewhere neither moves the diff nor lets a save replace it.
  const [pinned, setPinned] = useState<Rule>();
  const source = pinned ?? rule.data;
  const blueprints = useQuery({
    ...blueprintCatalogueOptions(),
    enabled: creating,
  });
  const contexts = useQuery(contextListOptions());
  const [chosenScope, setChosenScope] = useState<RuleScope>(noScope);
  // A rule keeps its blueprint and context.
  const scope: RuleScope = source
    ? { blueprintId: source.blueprint_id, contextId: source.context_id }
    : chosenScope;
  const revisions = useQuery(blueprintRevisionListOptions(scope.blueprintId));
  const publishedVersion = latestPublishedVersion(revisions.data);
  const blueprint = useQuery(
    blueprintRevisionOptions(scope.blueprintId, publishedVersion),
  );
  const scopeAttributes = useMemo(
    () => blueprint.data?.attributes.map(referenceAttribute),
    [blueprint.data],
  );

  const leaveEditor = () =>
    navigate(
      creating
        ? { to: ruleRoutes.list }
        : { params: { ruleId }, to: ruleRoutes.rule },
    );
  const editor = useDefinitionEditor({
    draftEditor: creating ? draftEditors.ruleCreate : draftEditors.ruleEdit,
    // A new rule's scope is part of the draft: it cannot change once saved.
    draftScope: creating
      ? {
          schema: ruleScopeDraftSchema,
          value: chosenScope,
          onRestore: setChosenScope,
        }
      : undefined,
    // Not by version: a revision saved elsewhere must not strand the draft,
    // which is offered with a warning that the rule has changed.
    draftResource: creating ? [] : [ruleId],
    onLeave: leaveEditor,
    ready: creating || Boolean(source),
    source: source?.definition,
    templates: ruleTemplates,
    // Examples name attributes, which only make sense for a blueprint.
    templatesReady: scope.blueprintId !== undefined,
  });
  const { definition, isDirty } = editor;
  if (!isDirty && rule.data && pinned !== rule.data) {
    setPinned(rule.data);
  }
  const { blueprintId, contextId } = scope;
  const scopeReady =
    blueprintId !== undefined && publishedVersion !== undefined;
  const ruleInput = (value: string): CreateRule | undefined =>
    blueprintId
      ? { blueprint_id: blueprintId, context_id: contextId, definition: value }
      : undefined;

  const save = useMutation({
    mutationFn: ({
      value,
      acceptExistingViolations,
    }: {
      value: string;
      acceptExistingViolations?: boolean;
    }) =>
      ruleId === undefined
        ? createRule(ruleInput(value)!)
        : updateRule(ruleId, {
            definition: value,
            expected_version: source?.version,
            accept_existing_violations: acceptExistingViolations,
          }),
    onSuccess: async (saved) => {
      editor.clearDraft();
      await queryClient.invalidateQueries({
        queryKey: ruleQueryKeys.definitions(),
      });
      navigate({ params: { ruleId: saved.id }, to: ruleRoutes.rule });
    },
  });
  const staleRule =
    save.error instanceof ApiRequestError &&
    save.error.code === STALE_RULE_CODE;
  // An enforcing change to an enabled rule waits for a dry run of it.
  const dryRunGate =
    save.error instanceof ApiRequestError &&
    dryRunGateCodes.includes(save.error.code ?? '')
      ? save.error
      : undefined;
  const canSave = !save.isPending && scopeReady && (creating || isDirty);
  const saveDefinition = () => {
    if (canSave) save.mutate({ value: definition });
  };
  const check = useDefinitionCheck({
    definition,
    enabled: scopeReady,
    kind: definitionKinds.rule,
    resourceId: ruleId,
    scope: `${blueprintId}:${publishedVersion}:${contextId}`,
    validate: (value, _, signal) => validateRule(ruleInput(value)!, signal),
  });

  if (!creating && !source) {
    return (
      <PageContainer>
        {rule.isPending ? (
          <LoadingState>{t('rules.loading')}</LoadingState>
        ) : (
          <QueryErrorNotice
            error={rule.error}
            isRetrying={rule.isFetching}
            onRetry={() => void rule.refetch()}
          />
        )}
      </PageContainer>
    );
  }

  const context = contexts.data?.find(({ id }) => id === contextId);
  const noPublishedRevision =
    blueprintId !== undefined &&
    revisions.isSuccess &&
    publishedVersion === undefined;
  return (
    <PageContainer>
      <PageHeader
        actions={
          <DefinitionEditorActions
            canSave={canSave}
            isDirty={isDirty}
            isSaving={save.isPending}
            onCancel={editor.cancel}
            onSave={saveDefinition}
            saveLabel={
              save.isPending ? t('rules.editor.saving') : t('rules.editor.save')
            }
          />
        }
        description={
          source
            ? t('rules.editor.editDescription', { version: source.version })
            : t('rules.editor.newRuleDescription')
        }
        icon={RuleIcon}
        title={
          source
            ? t('rules.editor.editTitle', { name: source.name })
            : t('rules.newRule')
        }
      />
      {creating ? (
        <RuleScopeFields
          blueprints={offeredBlueprints(blueprints.data ?? []).filter(
            (candidate) => candidate.kind === blueprintKinds.record,
          )}
          contexts={contexts.data ?? []}
          disabled={save.isPending}
          noPublishedRevision={noPublishedRevision}
          onChange={setChosenScope}
          scope={scope}
        />
      ) : (
        <Typography color="textSecondary" sx={{ mt: 2 }} variant="body2">
          {t('rules.editor.fixedScope', {
            blueprint: blueprint.data
              ? lexiconText(blueprint.data.blueprint.name)
              : loadingName,
            context:
              contextId === null
                ? t('rules.allContexts')
                : context
                  ? contextLabel(t, context.code)
                  : loadingName,
          })}
        </Typography>
      )}
      <ApiErrorAlert
        error={
          blueprints.error ??
          revisions.error ??
          blueprint.error ??
          contexts.error
        }
        sx={{ mt: 2 }}
      />
      {dryRunGate ? (
        <Alert
          action={
            canAcceptExistingViolations(dryRunGate) && (
              <Button
                color="inherit"
                disabled={save.isPending}
                onClick={() =>
                  save.mutate({
                    value: definition,
                    acceptExistingViolations: true,
                  })
                }
                size="small"
              >
                {t('rules.editor.saveAnyway')}
              </Button>
            )
          }
          severity="warning"
          sx={{ mt: 3 }}
        >
          {dryRunGateMessage(t, dryRunGate)}
        </Alert>
      ) : (
        <ApiErrorAlert error={save.error} sx={{ mt: 3 }} />
      )}
      {staleRule && <ApiErrorAlert error={rule.error} sx={{ mt: 1 }} />}
      {staleRule && (
        <Button
          disabled={rule.isFetching}
          onClick={async () => {
            const latest = await rule.refetch();
            // A failed load still holds the old revision as its data.
            if (latest.isSuccess) {
              setPinned(latest.data);
              save.reset();
            }
          }}
          size="small"
          sx={{ mt: 1 }}
        >
          {t('rules.editor.reviewLatest')}
        </Button>
      )}
      {editor.dialogs}
      <DefinitionWorkspace
        check={check}
        kind={definitionKinds.rule}
        onChange={editor.setDefinition}
        onSave={saveDefinition}
        preview={
          check.result && (
            <RulePreview
              attributes={blueprint.data?.attributes}
              rule={check.result}
            />
          )
        }
        readOnly={save.isPending}
        scopeAttributes={scopeAttributes}
        toolbar={
          editor.creating && (
            <DefinitionTemplatesButton
              disabled={save.isPending}
              onClick={editor.openTemplates}
            />
          )
        }
        value={definition}
      />
      {creating && !scopeReady ? (
        <Typography color="textSecondary" sx={{ mt: 1 }} variant="body2">
          {t('rules.editor.chooseBlueprint')}
        </Typography>
      ) : (
        <DefinitionSaveHint unchanged={!editor.creating && !isDirty} />
      )}
      {source && isDirty && (
        <SectionPaper>
          <RuleChangeDryRun
            definition={definition}
            disabled={save.isPending || check.result === undefined}
            blueprintId={source.blueprint_id}
            heading={
              <Box>
                <Typography component="h2" variant="h6">
                  {t('rules.editor.changesTitle')}
                </Typography>
                <Typography color="textSecondary" variant="body2">
                  {t('rules.editor.changesDescription')}
                </Typography>
              </Box>
            }
            ruleId={source.id}
          />
          <Box sx={{ mt: 2 }}>
            <Suspense
              fallback={
                <LoadingState>{t('rules.changelog.loadingDiff')}</LoadingState>
              }
            >
              <YamlDiffEditor
                modified={definition}
                modifiedTitle={t('rules.editor.unsavedChange')}
                original={source.definition}
                originalTitle={t('rules.changelog.currentRevisionOption', {
                  version: source.version,
                })}
              />
            </Suspense>
          </Box>
        </SectionPaper>
      )}
    </PageContainer>
  );
};
