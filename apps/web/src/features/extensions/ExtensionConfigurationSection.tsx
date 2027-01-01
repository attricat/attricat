import {
  Alert,
  Box,
  Button,
  Paper,
  Skeleton,
  Stack,
  ToggleButton,
  ToggleButtonGroup,
  Typography,
} from '@mui/material';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Suspense, useEffect, useId, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  configurationEditorModes,
  supportedOutletContextVersion,
  type ConfigurationEditorMode,
} from './constants';
import { invalidateExtensions } from './extensionPageUtils';
import {
  configureExtension,
  type ExtensionInstallation,
} from './managementApi';
import { NativeUi } from './native/NativeUi';
import { stopConfigurationHost } from './native/nativeRuntime';
import type { ExtensionConfigurationContext } from './outletContextSchemas';
import { extensionConfigurationEditorOptions } from './queryOptions';
import { errorMessage } from '../../api/errors';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { jsonEditorMinHeight } from '../../components/jsonEditorSize';
import { lazyComponent } from '../../components/lazyComponent';

// Monaco loads in its own chunk, only where configuration is shown.
const JsonEditor = lazyComponent(
  () => import('../../components/JsonEditor'),
  'JsonEditor',
);

const configurationIndentation = 2;

const parseConfiguration = (draft: string) => {
  try {
    return { ok: true as const, value: JSON.parse(draft) as unknown };
  } catch {
    return { ok: false as const };
  }
};

const formatConfiguration = (value: unknown) =>
  JSON.stringify(value, null, configurationIndentation);

/** The manifest's configuration schema, when the release declares one. */
const configurationSchema = (manifest: unknown) => {
  const schema = (manifest as { configuration?: { schema?: unknown } } | null)
    ?.configuration?.schema;
  return schema && typeof schema === 'object' && !Array.isArray(schema)
    ? (schema as Record<string, unknown>)
    : null;
};

type ExtensionConfigurationSectionProps = {
  canManage: boolean;
  extensionId: string;
  installation: ExtensionInstallation;
};

/**
 * The installation's configuration: the extension's own configuration editor
 * when its release declares one, and the JSON editor beside it as the
 * fallback. Both edit one draft, which the host validates and saves; the
 * extension only proposes. Without an editor, or when it fails, the JSON
 * editor is all there is.
 *
 * Remount this section (for example with the installed release as its key) to
 * hydrate the draft from a newly installed release's configuration.
 */
export const ExtensionConfigurationSection = ({
  canManage,
  extensionId,
  installation,
}: ExtensionConfigurationSectionProps) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const modeLabelId = useId();
  const config = useMutation({
    mutationFn: (value: unknown) => configureExtension(extensionId, value),
    onSuccess: () => invalidateExtensions(client),
  });
  const editorQuery = useQuery(
    extensionConfigurationEditorOptions(extensionId),
  );
  const editor = editorQuery.data ?? undefined;
  const [draft, setDraft] = useState(() =>
    formatConfiguration(installation.configuration),
  );
  const [jsonError, setJsonError] = useState<string>();
  const [chosenMode, setChosenMode] = useState<ConfigurationEditorMode>();
  const [editorFailed, setEditorFailed] = useState(false);
  // The visual editor is the default once the release turns out to have one;
  // a failed editor leaves the JSON editor in charge.
  const mode =
    chosenMode ??
    (editor && !editorFailed
      ? configurationEditorModes.visual
      : configurationEditorModes.json);
  // The last draft that parsed, which the visual editor keeps showing.
  const [lastValid, setLastValid] = useState<unknown>(
    installation.configuration,
  );
  // Proposals rewrite the draft, so the JSON editor remounts with it.
  const [jsonRevision, setJsonRevision] = useState(0);

  useEffect(
    () => () => {
      if (editor) stopConfigurationHost(editor);
    },
    [editor],
  );

  const schema = configurationSchema(installation.manifest);
  // The editor sees why the last save was refused, translated.
  const saveError = errorMessage(config.error) ?? '';
  const context = useMemo<ExtensionConfigurationContext>(
    () => ({
      context_version: supportedOutletContextVersion,
      configuration: lastValid,
      schema,
      read_only: !canManage,
      errors: saveError ? [saveError] : [],
    }),
    [canManage, lastValid, saveError, schema],
  );

  const changeDraft = (next: string) => {
    setDraft(next);
    setJsonError(undefined);
    const parsed = parseConfiguration(next);
    if (parsed.ok) setLastValid(parsed.value);
  };
  const propose = (proposed: unknown) => {
    if (!canManage || proposed === undefined) return;
    setDraft(formatConfiguration(proposed));
    setLastValid(proposed);
    setJsonError(undefined);
    setJsonRevision((revision) => revision + 1);
  };
  const changeMode = (next: ConfigurationEditorMode) => {
    // The visual editor would show an older draft than the one being typed.
    if (
      next === configurationEditorModes.visual &&
      !parseConfiguration(draft).ok
    ) {
      setJsonError(t('extensions.configurationEditor.fixJsonFirst'));
      return;
    }
    setChosenMode(next);
  };
  const save = () => {
    const parsed = parseConfiguration(draft);
    if (!parsed.ok) {
      setJsonError(t('extensions.configurationJsonError'));
      setChosenMode(configurationEditorModes.json);
      return;
    }
    config.mutate(parsed.value);
  };

  return (
    <Paper sx={{ p: 4 }}>
      <Stack
        direction="row"
        spacing={2}
        sx={{ alignItems: 'flex-start', justifyContent: 'space-between' }}
      >
        <Box>
          <Typography component="h2" variant="h6">
            {t('extensions.configuration')}
          </Typography>
          <Typography color="textSecondary" variant="body2">
            {t('extensions.serverValidation')}
          </Typography>
        </Box>
        {editor && (
          <Stack spacing={0.5} sx={{ alignItems: 'flex-end', flexShrink: 0 }}>
            <Typography
              color="textSecondary"
              id={modeLabelId}
              variant="caption"
            >
              {t('extensions.configurationEditor.mode')}
            </Typography>
            <ToggleButtonGroup
              aria-labelledby={modeLabelId}
              exclusive
              onChange={(_, next: ConfigurationEditorMode | null) => {
                // Choosing the selected button again keeps it.
                if (next !== null) changeMode(next);
              }}
              size="small"
              value={mode}
            >
              <ToggleButton value={configurationEditorModes.visual}>
                {t('extensions.configurationEditor.visual')}
              </ToggleButton>
              <ToggleButton value={configurationEditorModes.json}>
                {t('extensions.configurationEditor.json')}
              </ToggleButton>
            </ToggleButtonGroup>
          </Stack>
        )}
      </Stack>
      <ApiErrorAlert error={config.error} sx={{ mt: 2 }} />
      {editor && editorFailed && mode === configurationEditorModes.json && (
        <Alert role="status" severity="warning" sx={{ mt: 2 }}>
          {t('extensions.configurationEditor.failed', {
            extension: editor.extension_name,
          })}
        </Alert>
      )}
      {/* The visual editor stays mounted while the JSON editor is shown, so
          its own state survives switching. */}
      {editor && (
        <Box hidden={mode !== configurationEditorModes.visual} sx={{ mt: 2 }}>
          <NativeUi
            context={context}
            contribution={editor}
            onFailure={() => {
              setEditorFailed(true);
              setChosenMode(configurationEditorModes.json);
            }}
            onPropose={propose}
            onReady={() => setEditorFailed(false)}
          />
        </Box>
      )}
      {mode === configurationEditorModes.json && (
        <Suspense
          fallback={
            <Skeleton
              height={jsonEditorMinHeight}
              sx={{ mt: 2 }}
              variant="rectangular"
            />
          }
        >
          <Box sx={{ mt: 2 }}>
            <JsonEditor
              defaultValue={draft}
              error={jsonError}
              key={jsonRevision}
              label={t('extensions.jsonConfiguration')}
              onChange={changeDraft}
              readOnly={!canManage}
            />
          </Box>
        </Suspense>
      )}
      <Button
        disabled={!canManage || config.isPending}
        onClick={save}
        sx={{ mt: 2 }}
        variant="contained"
      >
        {t('extensions.saveConfiguration')}
      </Button>
    </Paper>
  );
};
