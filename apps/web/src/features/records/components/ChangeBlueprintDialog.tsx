import { useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { DiscardChangesDialog } from '../../drafts/DiscardChangesDialog';

/** Asks before choosing another blueprint drops the entered values. */
export const ChangeBlueprintDialog = ({
  onChange,
  onDiscard,
  onKeep,
  open,
}: {
  /** Called once the dialog has closed after the values were discarded. */
  onChange: () => void;
  onDiscard: () => void;
  onKeep: () => void;
  open: boolean;
}) => {
  const { t } = useTranslation();
  const changeConfirmed = useRef(false);
  return (
    <DiscardChangesDialog
      // Changing removes the button that opened it; focus moves to the
      // blueprint picker instead.
      disableRestoreFocus
      description={t('records.changeBlueprintDescription')}
      discardLabel={t('records.changeBlueprintConfirm')}
      onDiscard={() => {
        changeConfirmed.current = true;
        onDiscard();
      }}
      // The page is hidden from assistive technology until the dialog has
      // closed, so the picker can only take focus then.
      onExited={() => {
        if (!changeConfirmed.current) return;
        changeConfirmed.current = false;
        onChange();
      }}
      onKeep={onKeep}
      open={open}
      title={t('records.changeBlueprintTitle')}
    />
  );
};
