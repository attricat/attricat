import { Box, Chip, Stack, TextField } from '@mui/material';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../../components/iconSizes';
import { BlueprintIcon } from '../../../components/systemIcons';
import { blueprintKindLabel } from '../../blueprints/constants';
import { invalidCodeProblem } from '../../definition-editor/definitionNames';
import { unusedCode } from '../../definition-editor/unusedCode';
import { setBlueprintProperties } from '../definitionEdits';
import type { VisualBlueprint } from '../visualModel';
import { codeFromLabel } from '../codes';
import { CommitTextField } from './CommitTextField';
import { ColorSelect } from './ColorSelect';
import { EditorSection } from './EditorSection';

const noCodes: ReadonlySet<string> = new Set();

/** A blueprint's name, code, description and kind. */
export const BlueprintPropertiesSection = ({
  blueprint,
  creating,
  definition,
  onChange,
  readOnly,
  takenBlueprintCodes = noCodes,
}: {
  blueprint: VisualBlueprint;
  creating: boolean;
  definition: string;
  onChange: (definition: string) => void;
  readOnly: boolean;
  /** Codes other blueprints use, which a new blueprint cannot take. */
  takenBlueprintCodes?: ReadonlySet<string>;
}) => {
  const { t } = useTranslation();
  const [codeTouched, setCodeTouched] = useState(false);

  // While a blueprint is new, its code follows the name.
  const changeName = (name: string) =>
    onChange(
      setBlueprintProperties(
        definition,
        creating && !codeTouched && name.trim()
          ? {
              code: unusedCode(codeFromLabel(name), takenBlueprintCodes),
              name,
            }
          : { name },
      ),
    );

  return (
    <EditorSection title={t('blueprintVisual.blueprint.title')}>
      <Stack spacing={2.5}>
        <Stack direction={{ md: 'row', xs: 'column' }} spacing={2}>
          <TextField
            disabled={readOnly}
            helperText={t('blueprintVisual.blueprint.nameHelper')}
            label={t('blueprintVisual.blueprint.name')}
            onChange={(event) => changeName(event.target.value)}
            required
            size="small"
            sx={{ flex: 1 }}
            value={blueprint.name}
          />
          <CommitTextField
            disabled={readOnly || !creating}
            helperText={
              creating
                ? t('blueprintVisual.blueprint.codeHelper')
                : t('blueprintVisual.blueprint.codeLocked')
            }
            label={t('blueprintVisual.blueprint.code')}
            onCommit={(code) => {
              setCodeTouched(true);
              onChange(setBlueprintProperties(definition, { code }));
            }}
            size="small"
            sx={{ flex: 1 }}
            validate={(code) =>
              invalidCodeProblem(code) ??
              (takenBlueprintCodes.has(code)
                ? t('blueprintVisual.blueprint.codeTaken', { code })
                : undefined)
            }
            value={blueprint.code}
          />
        </Stack>
        <TextField
          disabled={readOnly}
          helperText={t('blueprintVisual.blueprint.descriptionHelper')}
          label={t('blueprintVisual.blueprint.description')}
          minRows={2}
          multiline
          onChange={(event) =>
            onChange(
              setBlueprintProperties(definition, {
                description: event.target.value,
              }),
            )
          }
          size="small"
          value={blueprint.description ?? ''}
        />
        <ColorSelect
          disabled={readOnly}
          value={blueprint.color}
          onChange={(color) =>
            onChange(setBlueprintProperties(definition, { color: color ?? '' }))
          }
        />
        <Box>
          <Chip
            icon={<BlueprintIcon aria-hidden size={compactIconSize} />}
            label={t('blueprintVisual.blueprint.kind', {
              kind: blueprintKindLabel(t, blueprint.kind),
            })}
            size="small"
            variant="outlined"
          />
        </Box>
      </Stack>
    </EditorSection>
  );
};
