import { useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  Alert,
  Button,
  FormControlLabel,
  Radio,
  RadioGroup,
  Stack,
  Typography,
} from '@mui/material';
import { UploadIcon } from 'lucide-react';
import {
  LEXICON_FILE_ACCEPT,
  lexiconImportModes,
  type LexiconImportMode,
  LEXICON_MANAGEMENT_NAMESPACES,
} from './constants';
import { canonicalLanguage, languageLabel } from './languages';
import { parseLexiconFile } from './lexiconFile';
import type { LexiconFile } from './schemas';
import { useLexiconMutations } from './useLexiconMutations';
import { ConfirmDialog } from '../../components/ConfirmDialog';

/** Imports a JSON or YAML lexicon file, the format `acli lexicon export` writes. */
export const ImportLexiconDialog = ({
  onClose,
  onImported,
}: {
  onClose: () => void;
  onImported: (language: string) => void;
}) => {
  const { i18n, t } = useTranslation(LEXICON_MANAGEMENT_NAMESPACES);
  const { importFile } = useLexiconMutations();
  /** The chosen file, its language in canonical form. */
  const [file, setFile] = useState<{ name: string; content: LexiconFile }>();
  const [fileError, setFileError] = useState<string>();
  const [mode, setMode] = useState<LexiconImportMode>(lexiconImportModes.merge);
  // Only the file chosen last counts, whichever is read first.
  const lastSelected = useRef<File>(undefined);
  const readFile = async (selected: File | undefined) => {
    lastSelected.current = selected;
    setFile(undefined);
    setFileError(undefined);
    if (!selected) return;
    let content: LexiconFile;
    try {
      content = await parseLexiconFile(selected.name, await selected.text());
    } catch {
      if (lastSelected.current === selected)
        setFileError(t('lexicon.invalidFile'));
      return;
    }
    if (lastSelected.current !== selected) return;
    const language = canonicalLanguage(content.language);
    if (language)
      setFile({ name: selected.name, content: { ...content, language } });
    else setFileError(t('lexicon.invalidLanguage'));
  };
  return (
    <ConfirmDialog
      confirmDisabled={!file}
      confirmLabel={t('lexicon.import')}
      destructive={mode === lexiconImportModes.replace}
      error={importFile.error}
      isPending={importFile.isPending}
      maxWidth="sm"
      onClose={onClose}
      onConfirm={() => {
        if (!file) return;
        importFile.mutate(
          { file: file.content, mode },
          {
            onSuccess: () => {
              onImported(file.content.language);
              onClose();
            },
          },
        );
      }}
      title={t('lexicon.importTranslations')}
    >
      <Stack spacing={2}>
        {t('lexicon.importDescription')}
        <Stack
          direction="row"
          spacing={1.5}
          sx={{ alignItems: 'center', flexWrap: 'wrap' }}
        >
          <Button
            component="label"
            disabled={importFile.isPending}
            startIcon={<UploadIcon />}
            variant="outlined"
          >
            {t('lexicon.chooseFile')}
            <input
              accept={LEXICON_FILE_ACCEPT}
              hidden
              onChange={(event) => void readFile(event.target.files?.[0])}
              onClick={(event) => {
                // Choosing the same file again, once corrected, is a change.
                event.currentTarget.value = '';
              }}
              type="file"
            />
          </Button>
          {file && (
            <Typography variant="body2">
              {t('lexicon.selectedFile', {
                name: file.name,
                count: file.content.entries.length,
                language: languageLabel(file.content.language, i18n.language),
              })}
            </Typography>
          )}
        </Stack>
        {fileError && <Alert severity="error">{fileError}</Alert>}
        <RadioGroup
          onChange={(event) => setMode(event.target.value as LexiconImportMode)}
          value={mode}
        >
          {Object.values(lexiconImportModes).map((option) => (
            <FormControlLabel
              control={<Radio />}
              key={option}
              label={t(`lexicon.importModes.${option}`)}
              value={option}
            />
          ))}
        </RadioGroup>
      </Stack>
    </ConfirmDialog>
  );
};
