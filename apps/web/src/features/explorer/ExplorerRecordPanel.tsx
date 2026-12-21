import { Box, ClickAwayListener, Paper } from '@mui/material';
import { useQueryClient } from '@tanstack/react-query';
import { ChevronDownIcon, ChevronUpIcon, Maximize2Icon } from 'lucide-react';
import { useEffect, useRef, type KeyboardEvent } from 'react';
import { useTranslation } from 'react-i18next';
import { RouterButton } from '../../components/RouterLink';
import { compactIconSize } from '../../components/iconSizes';
import { RecordPreview } from '../records/components/RecordPreview';
import { refreshStaleRecordSearches } from '../records/invalidateRecord';
import { lexiconText } from '../lexicon/lexicon';
import { recordPanelOpenerAttribute, recordPanelWidth } from './constants';
import { CloseIconButton } from '../../components/CloseIconButton';
import { LabeledIconButton } from '../../components/LabeledIconButton';

/** Another result's link switches the panel instead of closing it. */
const closesPanelOnClick = (event: MouseEvent | TouchEvent) =>
  !(
    event.target instanceof Element &&
    event.target.closest(`[${recordPanelOpenerAttribute}]`)
  );

/** Escape inside a field reverts it; menus opened from the panel are portalled. */
const closesPanelOnEscape = (event: KeyboardEvent<HTMLElement>) =>
  event.key === 'Escape' &&
  !event.defaultPrevented &&
  event.target instanceof Element &&
  event.currentTarget.contains(event.target) &&
  !event.target.closest(
    'input, textarea, [contenteditable="true"], [role="combobox"]',
  );

/** Keys that step through the results while no field is being edited. */
const stepKeys = { next: 'j', previous: 'k' } as const;

/**
 * A key pressed in the panel itself and not in a field. Dialogs and menus
 * opened from the panel are portalled; their keys are their own, such as a
 * letter that moves through a menu's items.
 */
const outsideField = (event: KeyboardEvent<HTMLElement>) =>
  !event.defaultPrevented &&
  !event.altKey &&
  !event.ctrlKey &&
  !event.metaKey &&
  event.target instanceof Element &&
  event.currentTarget.contains(event.target) &&
  !event.target.closest(
    'input, textarea, select, [contenteditable="true"], [role="combobox"], [role="textbox"]',
  );

type Props = {
  /** The Explorer's context, shown until another is chosen in the panel. */
  contextId?: string;
  recordId: string;
  onClose: () => void;
  /** Shows another record in the panel, such as a new duplicate. */
  onOpenRecord: (recordId: string) => void;
  /**
   * The loaded results in order, so the panel can step to the record before
   * or after this one without going back to the table.
   */
  resultIds?: readonly string[];
};

/**
 * The record page's preview and actions in a panel floating over the
 * Explorer results.
 */
export const ExplorerRecordPanel = ({
  contextId,
  recordId,
  onClose,
  onOpenRecord,
  resultIds = [],
}: Props) => {
  const { t } = useTranslation();
  const position = resultIds.indexOf(recordId);
  const previousId = position > 0 ? resultIds[position - 1] : undefined;
  const nextId = position >= 0 ? resultIds[position + 1] : undefined;
  const canStep = position >= 0 && resultIds.length > 1;
  const client = useQueryClient();
  const panelRef = useRef<HTMLElement>(null);

  // Edits only mark the results stale so rows stay put while the panel is
  // open; bring them up to date once it closes or shows another record.
  useEffect(
    () => () => void refreshStaleRecordSearches(client),
    [client, recordId],
  );

  // Moves keyboard and screen reader users to the record they opened.
  useEffect(() => {
    panelRef.current?.focus();
  }, [recordId]);
  // A press that starts in the panel, such as one opening a select whose
  // backdrop then takes the release, ends in a click on the page body.
  // Document listeners run before React's, which mark presses inside.
  const pressedInside = useRef(false);
  useEffect(() => {
    const resetPress = () => {
      pressedInside.current = false;
    };
    document.addEventListener('pointerdown', resetPress, true);
    return () => document.removeEventListener('pointerdown', resetPress, true);
  }, []);

  return (
    // Dialogs, drawers and menus opened from the panel are portalled but
    // still count as inside it.
    <ClickAwayListener
      onClickAway={(event) => {
        // A press answers one click only; a later keyboard click outside, which
        // has no press, still closes the panel.
        const startedInside = pressedInside.current;
        pressedInside.current = false;
        if (!startedInside && closesPanelOnClick(event)) onClose();
      }}
    >
      {/* Holds the panel without affecting its fixed layout. */}
      <Box
        onPointerDownCapture={() => {
          pressedInside.current = true;
        }}
        sx={{ display: 'contents' }}
      >
        <RecordPreview
          compact
          drawerOffset={recordPanelWidth}
          recordId={recordId}
          initialContextId={contextId}
          // Context, dialogs and unsaved edits belong to one record.
          key={recordId}
          onDeleted={onClose}
          onDuplicated={(copy) => onOpenRecord(copy.id)}
          showComments
          renderFrame={({ blueprint, children, headerActions }) => (
            <Paper
              // Named for assistive technology only; the record heading inside
              // already identifies it visually.
              aria-label={
                blueprint
                  ? t('explorer.recordPanelTitle', {
                      blueprint: lexiconText(blueprint.name),
                    })
                  : t('records.recordPreview')
              }
              component="aside"
              // Overlay elevation; the panel floats over the results without a
              // backdrop so other rows stay clickable.
              elevation={16}
              onKeyDown={(event) => {
                if (closesPanelOnEscape(event)) onClose();
                else if (!outsideField(event)) return;
                else if (event.key === stepKeys.next && nextId)
                  onOpenRecord(nextId);
                else if (event.key === stepKeys.previous && previousId)
                  onOpenRecord(previousId);
              }}
              ref={panelRef}
              sx={{
                borderLeft: 1,
                borderLeftColor: 'divider',
                borderRadius: 0,
                height: '100dvh',
                outline: 'none',
                overflowY: 'auto',
                position: 'fixed',
                px: 4,
                py: 6,
                right: 0,
                top: 0,
                width: recordPanelWidth,
                zIndex: 'drawer',
              }}
              tabIndex={-1}
            >
              <Box
                sx={{
                  alignItems: 'center',
                  display: 'flex',
                  flexWrap: 'wrap',
                  gap: 1,
                  mb: 2,
                }}
              >
                {headerActions}
                {canStep && (
                  <Box sx={{ display: 'flex', ml: 'auto' }}>
                    <LabeledIconButton
                      disabled={!previousId}
                      label={t('explorer.previousRecord', {
                        key: stepKeys.previous.toUpperCase(),
                      })}
                      onClick={() => previousId && onOpenRecord(previousId)}
                      size="small"
                    >
                      <ChevronUpIcon size={compactIconSize} />
                    </LabeledIconButton>
                    <LabeledIconButton
                      disabled={!nextId}
                      label={t('explorer.nextRecord', {
                        key: stepKeys.next.toUpperCase(),
                      })}
                      onClick={() => nextId && onOpenRecord(nextId)}
                      size="small"
                    >
                      <ChevronDownIcon size={compactIconSize} />
                    </LabeledIconButton>
                  </Box>
                )}
                <RouterButton
                  params={{ recordId }}
                  size="small"
                  startIcon={<Maximize2Icon size={compactIconSize} />}
                  sx={canStep ? undefined : { ml: 'auto' }}
                  to="/records/$recordId"
                >
                  {t('explorer.openFullPage')}
                </RouterButton>
                <CloseIconButton
                  label={t('explorer.closeRecordPanel')}
                  onClick={onClose}
                />
              </Box>
              {children}
            </Paper>
          )}
        />
      </Box>
    </ClickAwayListener>
  );
};
