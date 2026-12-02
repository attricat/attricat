import { Stack } from '@mui/material';
import { useTranslation } from 'react-i18next';
import type { Blueprint } from '../blueprints/api';
import type { AttributeContext } from '../contexts/api';
import { blueprintKinds } from '../blueprints/constants';
import { contextLabel } from '../contexts/defaultContext';
import type { FindingsSearch, Rule } from './api';
import { RuleListFilter } from './RuleListFilter';
import { blueprintFilterOptions, ruleFilterOptions } from './ruleFilterOptions';
import { findingSeverities, findingStateFilters } from './constants';

/** Narrows the findings by state, severity, rule, blueprint and context. */
export const FindingsFilters = ({
  blueprints,
  contexts,
  filters,
  onChange,
  rules,
}: {
  blueprints: readonly Blueprint[];
  contexts: readonly AttributeContext[];
  filters: FindingsSearch;
  onChange: (filters: FindingsSearch) => void;
  rules: readonly Rule[];
}) => {
  const { t } = useTranslation();
  const any = t('rules.filters.any');
  const setFilter =
    (key: keyof FindingsSearch) => (value: string | undefined) =>
      onChange({ ...filters, [key]: value });
  return (
    <Stack
      aria-label={t('rules.filters.label')}
      component="search"
      direction="row"
      spacing={2}
      useFlexGap
      sx={{ flexWrap: 'wrap', p: 2 }}
    >
      <RuleListFilter
        label={t('rules.columns.state')}
        onChange={setFilter('state')}
        options={Object.values(findingStateFilters).map((state) => ({
          value: state,
          label: t(`rules.filters.states.${state}`),
        }))}
        value={filters.state ?? findingStateFilters.unresolved}
      />
      <RuleListFilter
        anyLabel={any}
        label={t('rules.columns.severity')}
        onChange={setFilter('severity')}
        options={[...Object.values(findingSeverities)]
          .reverse()
          .map((severity) => ({
            value: severity,
            label: t(`rules.severities.${severity}`),
          }))}
        value={filters.severity}
      />
      <RuleListFilter
        anyLabel={any}
        label={t('rules.columns.rule')}
        onChange={setFilter('rule')}
        options={ruleFilterOptions(rules)}
        value={filters.rule}
      />
      <RuleListFilter
        anyLabel={any}
        label={t('rules.filters.blueprint')}
        onChange={setFilter('blueprint')}
        options={blueprintFilterOptions(
          blueprints.filter(
            (blueprint) => blueprint.kind === blueprintKinds.record,
          ),
        )}
        value={filters.blueprint}
      />
      <RuleListFilter
        anyLabel={any}
        label={t('rules.filters.context')}
        onChange={setFilter('context')}
        options={contexts.map((context) => ({
          value: context.id,
          label: contextLabel(t, context.code),
        }))}
        value={filters.context}
      />
    </Stack>
  );
};
