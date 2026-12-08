import {
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
} from '@mui/material';
import { EyeIcon } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../../components/iconSizes';
import {
  DefinitionCursorContext,
  DefinitionRevealContext,
} from '../../definition-editor/definitionReveal';
import { useViewPreview } from './viewPreviewContext';

/**
 * Opens the draft's views at full size, on view `view`, as the blueprint's
 * Views tab shows them; nothing without a preview to show.
 */
export const ViewPreviewButton = ({
  title,
  view,
}: {
  /** The view's name as the editor shows it. */
  title: string;
  view: string;
}) => {
  const { t } = useTranslation();
  const renderPreview = useViewPreview();
  const [open, setOpen] = useState(false);
  if (!renderPreview) return null;
  const close = () => setOpen(false);
  return (
    <>
      <Button
        onClick={() => setOpen(true)}
        startIcon={<EyeIcon aria-hidden size={compactIconSize} />}
        sx={{ flexShrink: 0, whiteSpace: 'nowrap' }}
      >
        {t('blueprintVisual.views.preview')}
      </Button>
      <Dialog fullWidth maxWidth="lg" onClose={close} open={open}>
        <DialogTitle>
          {t('blueprintVisual.views.previewTitle', { view: title })}
        </DialogTitle>
        <DialogContent>
          {/* Shown on its own: it neither follows nor leads to the editor. */}
          <DefinitionRevealContext value={null}>
            <DefinitionCursorContext value={undefined}>
              {open && renderPreview(view)}
            </DefinitionCursorContext>
          </DefinitionRevealContext>
        </DialogContent>
        <DialogActions>
          <Button onClick={close}>{t('common.close')}</Button>
        </DialogActions>
      </Dialog>
    </>
  );
};
