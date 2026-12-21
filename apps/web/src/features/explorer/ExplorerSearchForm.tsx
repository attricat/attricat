import { useForm } from '@tanstack/react-form';
import {
  Badge,
  Box,
  Button,
  Link,
  MenuItem,
  Paper,
  Popover,
  Stack,
  TextField,
  Typography,
  useMediaQuery,
  useTheme,
} from '@mui/material';
import {
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from 'react';
import { useTranslation } from 'react-i18next';
import { ExternalLinkIcon, RotateCcwIcon, SearchIcon } from 'lucide-react';
import { useDocumentationUrl } from '../../app/documentation';
import { smallIconSize } from '../../components/iconSizes';
import { SearchScopeIcon } from '../../components/systemIcons';
import { useLatestCallback } from '../../components/useLatestCallback';
import type { AttributeContext } from '../contexts/api';
import { defaultContextCode } from '../contexts/constants';
import { contextLabel } from '../contexts/defaultContext';
import type { Blueprint, BlueprintWithAttributes } from '../records/api';
import {
  pendingVersionPlaceholder,
  searchScopePopoverWidth,
  searchSyntaxPopoverMaxWidth,
  versionScopes,
} from './constants';
import { ExplorerBlueprintPicker } from './ExplorerBlueprintPicker';
import { ExplorerQueryInput } from './ExplorerQueryInput';
import type { ExplorerSearch } from './search';
import { LabeledIconButton } from '../../components/LabeledIconButton';

type SearchFormValues = {
  blueprint: string;
  query: string;
  versionScope: string;
};

const searchFormValues = (
  search: ExplorerSearch,
  currentVersion: number | undefined,
): SearchFormValues => ({
  blueprint: search.blueprint ?? '',
  query: search.query ?? '',
  versionScope: search.allVersions
    ? versionScopes.all
    : // Naming the current version explicitly is still the default scope.
      search.version === undefined || search.version === currentVersion
      ? versionScopes.current
      : String(search.version),
});

type Props = {
  blueprints: Blueprint[];
  /** Schema of the selected blueprint, used for query autocomplete. */
  blueprintSchema?: BlueprintWithAttributes;
  currentVersion?: number;
  revisions?: Blueprint[];
  revisionsError?: string;
  revisionsLoading?: boolean;
  search: ExplorerSearch;
  onRetryRevisions?: () => void;
  /**
   * Runs a search. `replace` marks one that followed typing, which should
   * replace the history entry instead of adding one for every pause.
   */
  onSubmit: (value: ExplorerSearch, options: { replace: boolean }) => void;
  lockedBlueprint?: boolean;
  /** Applies a blueprint choice at once instead of on submit. */
  onBlueprintChange?: (blueprint: string) => void;
  contexts?: AttributeContext[];
  contextCode?: string;
  onContextChange?: (contextCode: string) => void;
  /** Controls rendered before the search fields, such as saved searches. */
  startActions?: ReactNode;
  /** Controls rendered after the search button, such as sharing. */
  endActions?: ReactNode;
  queryInputRef?: RefObject<HTMLInputElement | null>;
};

const inlineActionSx = { alignSelf: 'center', display: 'flex' } as const;

export const ExplorerSearchForm = ({
  blueprints,
  blueprintSchema,
  currentVersion,
  revisions = [],
  revisionsError,
  revisionsLoading = false,
  search,
  onRetryRevisions,
  onSubmit,
  lockedBlueprint = false,
  onBlueprintChange,
  contexts = [],
  contextCode = defaultContextCode,
  onContextChange,
  startActions,
  endActions,
  queryInputRef,
}: Props) => {
  const { t } = useTranslation();
  const documentationUrl = useDocumentationUrl();
  const theme = useTheme();
  // Wide layouts keep the actions beside the search input; narrow layouts
  // move them above the stacked fields.
  const inlineActions = useMediaQuery(theme.breakpoints.up('md'));
  const [syntaxAnchor, setSyntaxAnchor] = useState<HTMLElement | null>(null);
  const [scopeAnchor, setScopeAnchor] = useState<HTMLElement | null>(null);
  const scopePopoverId = useId();
  const [queryErrorContainer, setQueryErrorContainer] =
    useState<HTMLElement | null>(null);
  const submitValues = (value: SearchFormValues, replace = false) => {
    const historicalVersion = Number(value.versionScope);
    const next = {
      blueprint: value.blueprint || undefined,
      ...(value.versionScope === versionScopes.all
        ? { allVersions: true }
        : Number.isInteger(historicalVersion)
          ? { version: historicalVersion }
          : {}),
      query: value.query || undefined,
    };
    onSubmit(next, { replace });
  };
  // The query a pause in typing searched for. When the URL catches up with
  // it, the field keeps what has been typed since.
  const settledQuery = useRef<string | undefined>(undefined);
  const form = useForm({
    defaultValues: searchFormValues(search, currentVersion),
    onSubmit: ({ value }) => submitValues(value),
  });

  const settleQuery = useLatestCallback((query: string) => {
    settledQuery.current = query;
    submitValues({ ...form.state.values, query }, true);
  });

  // The URL's query the field last showed. Anything else that resets the
  // form, such as the blueprint's revisions arriving, leaves typed text alone.
  const shownQuery = useRef(search.query ?? '');
  useEffect(() => {
    const urlQuery = search.query ?? '';
    const typedSince =
      settledQuery.current === urlQuery || shownQuery.current === urlQuery;
    settledQuery.current = undefined;
    shownQuery.current = urlQuery;
    form.reset(
      searchFormValues(
        {
          allVersions: search.allVersions,
          blueprint: search.blueprint,
          query: typedSince ? form.state.values.query : search.query,
          version: search.version,
        },
        currentVersion,
      ),
      // The form's defaults stay what the URL says. Were they the kept text,
      // the next render would see them differ and put the URL's query back.
      { keepDefaultValues: true },
    );
  }, [
    currentVersion,
    form,
    search.allVersions,
    search.blueprint,
    search.query,
    search.version,
  ]);

  const historicalRevisions = revisions
    .filter((revision) => revision.version !== currentVersion)
    .sort((left, right) => right.version - left.version);
  const contextChoice = onContextChange && contexts.length > 1;
  const versionScope = searchFormValues(search, currentVersion).versionScope;
  const versionLabel =
    versionScope === versionScopes.current
      ? t('explorer.currentVersion', {
          version: currentVersion ?? pendingVersionPlaceholder,
        })
      : versionScope === versionScopes.all
        ? t('explorer.allVersions')
        : t('explorer.version', { version: versionScope });
  const scopeLabel = t('explorer.searchScopeSummary', {
    scope: !contextChoice
      ? versionLabel
      : contextCode === defaultContextCode
        ? t('explorer.searchScopePartsInDefaultContext', {
            version: versionLabel,
          })
        : t('explorer.searchScopeParts', {
            context: contextCode,
            version: versionLabel,
          }),
  });
  // Highlighted whenever the scope narrows or widens what a plain search shows.
  const scopeChanged =
    versionScope !== versionScopes.current ||
    contextCode !== defaultContextCode;
  const scopeButton = search.blueprint && (
    <LabeledIconButton
      label={scopeLabel}
      aria-controls={scopeAnchor ? scopePopoverId : undefined}
      aria-expanded={Boolean(scopeAnchor)}
      aria-haspopup="true"

      color={revisionsError ? 'error' : scopeChanged ? 'primary' : 'default'}
      onClick={(event) => setScopeAnchor(event.currentTarget)}
      sx={[
        { alignSelf: 'center', flexShrink: 0 },
        scopeChanged && {
          bgcolor: 'action.selected',
          '&:hover': { bgcolor: 'action.focus' },
        },
      ]}
    >
      {/* The dot marks a non-default scope; the label announces it. */}
      <Badge
        aria-hidden
        color={revisionsError ? 'error' : 'primary'}
        invisible={!scopeChanged && !revisionsError}
        overlap="circular"
        variant="dot"
      >
        <SearchScopeIcon size={smallIconSize} />
      </Badge>
    </LabeledIconButton>
  );

  return (
    <Paper
      component="form"
      onSubmit={(event) => {
        event.preventDefault();
        void form.handleSubmit();
      }}
      sx={{
        mt: 2.5,
        p: 1.5,
      }}
    >
      {!inlineActions && (startActions || endActions || scopeButton) && (
        <Stack direction="row" sx={{ justifyContent: 'space-between', mb: 1 }}>
          <Stack direction="row" spacing={0.5}>
            {startActions}
            {scopeButton}
          </Stack>
          <span>{endActions}</span>
        </Stack>
      )}
      <Stack direction={inlineActions ? 'row' : 'column'} spacing={1.5}>
        {inlineActions && startActions && (
          <Box sx={inlineActionSx}>{startActions}</Box>
        )}
        {!lockedBlueprint && (
          <form.Field name="blueprint">
            {(field) => (
              <ExplorerBlueprintPicker
                blueprints={blueprints}
                onChange={(blueprint) => {
                  field.handleChange(blueprint);
                  onBlueprintChange?.(blueprint);
                }}
                value={field.state.value}
              />
            )}
          </form.Field>
        )}
        {inlineActions && scopeButton}
        <form.Field name="query">
          {(field) => (
            <ExplorerQueryInput
              blueprint={blueprintSchema}
              blueprints={blueprints}
              committedValue={search.query ?? ''}
              errorContainer={queryErrorContainer}
              onChange={field.handleChange}
              onSettle={settleQuery}
              onShowSyntax={setSyntaxAnchor}
              queryInputRef={queryInputRef}
              value={field.state.value}
            />
          )}
        </form.Field>
        <Button
          startIcon={<SearchIcon />}
          sx={{ flexShrink: 0 }}
          type="submit"
          variant="contained"
        >
          {t('explorer.search')}
        </Button>
        {inlineActions && endActions && (
          <Box sx={inlineActionSx}>{endActions}</Box>
        )}
      </Stack>
      <div ref={setQueryErrorContainer} />
      <Popover
        anchorEl={scopeAnchor}
        anchorOrigin={{ horizontal: 'left', vertical: 'bottom' }}
        onClose={() => setScopeAnchor(null)}
        open={Boolean(scopeAnchor) && Boolean(search.blueprint)}
        slotProps={{
          paper: {
            id: scopePopoverId,
            sx: { p: 2, width: searchScopePopoverWidth },
          },
        }}
      >
        <Stack spacing={2}>
          <form.Field name="versionScope">
            {(field) => (
              <TextField
                disabled={revisionsLoading}
                error={Boolean(revisionsError)}
                fullWidth
                helperText={revisionsError}
                label={t('explorer.versionScope')}
                onChange={(event) => {
                  const versionScope = event.target.value;
                  field.handleChange(versionScope);
                  submitValues({ ...form.state.values, versionScope });
                  setScopeAnchor(null);
                }}
                select
                value={field.state.value}
              >
                <MenuItem value={versionScopes.current}>
                  {t('explorer.currentVersion', {
                    version: currentVersion ?? pendingVersionPlaceholder,
                  })}
                </MenuItem>
                {historicalRevisions.map((revision) => (
                  <MenuItem
                    key={revision.version}
                    value={String(revision.version)}
                  >
                    {t('explorer.version', { version: revision.version })}
                  </MenuItem>
                ))}
                <MenuItem value={versionScopes.all}>
                  {t('explorer.allVersions')}
                </MenuItem>
              </TextField>
            )}
          </form.Field>
          {revisionsError && onRetryRevisions && (
            <Button
              onClick={onRetryRevisions}
              startIcon={<RotateCcwIcon />}
              sx={{ alignSelf: 'start' }}
              variant="text"
            >
              {t('explorer.retry')}
            </Button>
          )}
          {/* Only worth choosing once there is more than the default. */}
          {contextChoice && (
            <TextField
              fullWidth
              label={t('explorer.context')}
              onChange={(event) => {
                onContextChange(event.target.value);
                setScopeAnchor(null);
              }}
              select
              value={contextCode}
            >
              {contexts.map((context) => (
                <MenuItem key={context.id} value={context.code}>
                  {contextLabel(t, context.code)}
                </MenuItem>
              ))}
            </TextField>
          )}
        </Stack>
      </Popover>
      <Popover
        anchorEl={syntaxAnchor}
        anchorOrigin={{ horizontal: 'right', vertical: 'bottom' }}
        onClose={() => setSyntaxAnchor(null)}
        open={Boolean(syntaxAnchor)}
        slotProps={{
          paper: { sx: { maxWidth: searchSyntaxPopoverMaxWidth, p: 2 } },
        }}
        transformOrigin={{ horizontal: 'right', vertical: 'top' }}
      >
        <Typography variant="body2">{t('explorer.queryExamples')}</Typography>
        <Link
          href={documentationUrl('searchSyntax')}
          rel="noopener noreferrer"
          sx={{
            alignItems: 'center',
            display: 'inline-flex',
            gap: 0.5,
            mt: 1.5,
          }}
          target="_blank"
          variant="body2"
        >
          {t('explorer.searchSyntaxGuide')}
          <ExternalLinkIcon aria-hidden size={smallIconSize} />
        </Link>
      </Popover>
    </Paper>
  );
};
