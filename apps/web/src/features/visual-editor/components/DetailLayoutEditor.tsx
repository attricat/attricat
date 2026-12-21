import { RestrictToVerticalAxis } from '@dnd-kit/abstract/modifiers';
import { DragDropProvider } from '@dnd-kit/react';
import {
  Alert,
  Box,
  Button,
  Chip,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  List,
  ListItemButton,
  ListItemText,
  Paper,
  Stack,
  Typography,
} from '@mui/material';
import { CodeIcon, LayoutTemplateIcon, PlusIcon } from 'lucide-react';
import { useMemo, useRef, useState } from 'react';
import { move } from '@dnd-kit/helpers';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../../components/iconSizes';
import { lexiconText } from '../../lexicon/lexicon';
import { attributeLabel } from '../../records/recordDisplay';
import { dragAnnouncementPlugins } from '../../../components/dragAccessibility';
import { fieldKinds, labelFieldKinds } from '../constants';
import {
  appendListPath,
  createLayout,
  insertBlock,
  moveBlock,
} from '../layoutEdits';
import {
  blockFor,
  blockTypeLabelKey,
  isPlaceable,
  layoutOrder,
  listTargets,
  type LayoutOrder,
} from '../layoutBlocks';
import {
  isContainerType,
  isWithin,
  pathId,
  placedFields,
  type IncomingRelationship,
  type LayoutBlock,
  type LayoutPath,
} from '../layoutModel';
import { viewBlockTypes } from '../../views/schemas';
import type { CatalogueBlueprint } from '../fieldPaths';
import type { VisualBlueprint } from '../visualModel';
import { AddFieldPicker } from './AddFieldPicker';
import { IncomingRelationshipPicker } from './IncomingRelationshipPicker';
import { ContainerBody } from './LayoutBlockItem';
import { BlockSettings } from './LayoutBlockSettings';
import {
  LayoutEditorContext,
  type BlockAnnouncement,
} from './layoutEditorContext';
import { useBlockTitle, useBlockTypeName } from './useBlockTitle';

/** The list a block is in, and its place there, by the block's id. */
const locateBlock = (lists: LayoutOrder['lists'], id: string) => {
  for (const [list, ids] of Object.entries(lists)) {
    const index = ids.indexOf(id);
    if (index >= 0) return { index, list };
  }
  return undefined;
};

/** Blocks are dragged up and down, within their list or into another. */
const verticalOnly = [RestrictToVerticalAxis];

/** Asks where to move a block, among every other list of the layout. */
const MoveBlockDialog = ({
  block,
  onClose,
  onMove,
  root,
}: {
  block: LayoutBlock;
  onClose: () => void;
  onMove: (list: LayoutPath, count: number) => void;
  root: LayoutBlock;
}) => {
  const { t } = useTranslation();
  const typeName = useBlockTypeName();
  const title = useBlockTitle()(block);
  const own = pathId(block.path.slice(0, -1));
  const targets = listTargets(root).filter(
    ({ path }) => pathId(path) !== own && !isWithin(path, block.path),
  );
  return (
    <Dialog fullWidth maxWidth="xs" onClose={onClose} open>
      <DialogTitle>
        {t('blueprintVisual.layout.moveDialog.title', { block: title })}
      </DialogTitle>
      <DialogContent>
        {targets.length === 0 ? (
          <Typography color="textSecondary">
            {t('blueprintVisual.layout.moveDialog.none')}
          </Typography>
        ) : (
          <List>
            {targets.map((target) => (
              <ListItemButton
                key={pathId(target.path)}
                onClick={() => onMove(target.path, target.count)}
              >
                <ListItemText
                  primary={target.trail
                    .map(({ label, type }) =>
                      label !== undefined
                        ? lexiconText(label) ||
                          t('blueprintVisual.layout.unnamed')
                        : typeName(type),
                    )
                    .join(' › ')}
                  secondary={t('blueprintVisual.layout.moveDialog.count', {
                    count: target.count,
                  })}
                />
              </ListItemButton>
            ))}
          </List>
        )}
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>{t('common.cancel')}</Button>
      </DialogActions>
    </Dialog>
  );
};

/** Asks which attribute a new field block shows. */
const AddFieldDialog = ({
  blueprint,
  onAdd,
  onClose,
  placed,
}: {
  blueprint: VisualBlueprint;
  onAdd: (code: string) => void;
  onClose: () => void;
  placed: ReadonlySet<string>;
}) => {
  const { t } = useTranslation();
  const options = blueprint.attributes
    .filter(isPlaceable)
    // Attributes not on the page yet come first.
    .sort(
      (left, right) =>
        Number(placed.has(left.code)) - Number(placed.has(right.code)),
    )
    .map((attribute) => ({
      label: placed.has(attribute.code)
        ? t('blueprintVisual.layout.alreadyPlaced', {
            attribute: attributeLabel(attribute),
          })
        : attributeLabel(attribute),
      path: attribute.code,
    }));
  return (
    <Dialog fullWidth maxWidth="xs" onClose={onClose} open>
      <DialogTitle>{t('blueprintVisual.layout.addField')}</DialogTitle>
      <DialogContent>
        <Box sx={{ pt: 1 }}>
          <AddFieldPicker
            disabled={false}
            label={t('blueprintVisual.layout.attribute')}
            onAdd={onAdd}
            options={options}
          />
        </Box>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>{t('common.cancel')}</Button>
      </DialogActions>
    </Dialog>
  );
};

/** Asks which records linking here a new incoming list shows. */
const AddIncomingDialog = ({
  blueprintCode,
  catalogue,
  onAdd,
  onClose,
}: {
  blueprintCode: string;
  catalogue: ReadonlyMap<string, CatalogueBlueprint>;
  onAdd: (relationship: IncomingRelationship) => void;
  onClose: () => void;
}) => {
  const { t } = useTranslation();
  return (
    <Dialog fullWidth maxWidth="sm" onClose={onClose} open>
      <DialogTitle>{t('blueprintVisual.layout.addIncoming')}</DialogTitle>
      <DialogContent>
        <Typography color="textSecondary" sx={{ mb: 2 }} variant="body2">
          {t('blueprintVisual.layout.incoming.addDescription')}
        </Typography>
        <IncomingRelationshipPicker
          addLabel={t('blueprintVisual.layout.add')}
          blueprintCode={blueprintCode}
          catalogue={catalogue}
          disabled={false}
          onAdd={onAdd}
          sourceLabel={t('blueprintVisual.layout.incoming.source')}
        />
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>{t('common.cancel')}</Button>
      </DialogActions>
    </Dialog>
  );
};

/**
 * The record page layout: a tree of blocks to add, arrange and set up, and
 * the attributes it leaves out.
 */
export const DetailLayoutEditor = ({
  blueprint,
  catalogue,
  definition,
  disabled,
  focusedBlock,
  onChange,
  onFocusBlock,
  onShowYaml,
}: {
  blueprint: VisualBlueprint;
  /** The workspace's record blueprints, whose records can link here. */
  catalogue: ReadonlyMap<string, CatalogueBlueprint>;
  definition: string;
  disabled: boolean;
  /** The block whose settings are open, which the preview also shows. */
  focusedBlock?: LayoutPath;
  onChange: (definition: string) => void;
  /** Shows a block, or the whole layout, in the preview. */
  onFocusBlock: (path: LayoutPath | undefined) => void;
  onShowYaml: () => void;
}) => {
  const { t } = useTranslation();
  const root = blueprint.views.detail;
  const [moving, setMoving] = useState<LayoutBlock>();
  const [addingTo, setAddingTo] = useState<LayoutPath>();
  const [addingIncoming, setAddingIncoming] = useState<{
    listPath: LayoutPath;
    count: number;
  }>();
  const attributes = useMemo(
    () =>
      new Map(
        blueprint.attributes.map((attribute) => [attribute.code, attribute]),
      ),
    [blueprint.attributes],
  );
  // While a block is dragged, the lists show where it would go.
  const [dragged, setDragged] = useState<LayoutOrder['lists']>();
  const draggedRef = useRef<LayoutOrder['lists']>(undefined);
  const showDragged = (lists: LayoutOrder['lists'] | undefined) => {
    draggedRef.current = lists;
    setDragged(lists);
  };
  const saved = useMemo(() => root && layoutOrder(root), [root]);
  const announced = useMemo(() => new Map<string, BlockAnnouncement>(), []);
  const plugins = useMemo(
    () =>
      dragAnnouncementPlugins({
        // Blocks are in many lists; each is counted with the list it is in.
        count: 0,
        describe: (id) => {
          const block = announced.get(id);
          return { count: String(block?.count ?? 0), item: block?.title ?? id };
        },
        messages: {
          cancel: 'blueprintVisual.list.dragCancel',
          end: 'blueprintVisual.list.dragEnd',
          instructions: 'blueprintVisual.drag.instructions',
          over: 'blueprintVisual.list.dragOver',
          start: 'blueprintVisual.list.dragStart',
        },
        t,
      }),
    [announced, t],
  );

  if (!root) {
    const heading =
      blueprint.views.dropdownOption?.fields.filter((code) =>
        labelFieldKinds.has(attributes.get(code)?.kind ?? fieldKinds.other),
      ) ?? [];
    return (
      <Button
        disabled={disabled}
        onClick={() =>
          onChange(
            createLayout(definition, {
              blocks: blueprint.attributes
                .filter(
                  (attribute) =>
                    isPlaceable(attribute) && !heading.includes(attribute.code),
                )
                .map(blockFor),
              headingFields: heading,
            }),
          )
        }
        startIcon={<LayoutTemplateIcon aria-hidden size={compactIconSize} />}
        sx={{ alignSelf: 'flex-start' }}
        variant="contained"
      >
        {t('blueprintVisual.layout.create')}
      </Button>
    );
  }
  if (!isContainerType(root.type))
    return (
      <Alert
        action={
          <Button
            color="inherit"
            onClick={onShowYaml}
            size="small"
            startIcon={<CodeIcon aria-hidden size={compactIconSize} />}
            sx={{ whiteSpace: 'nowrap' }}
          >
            {t('blueprintVisual.editInYaml')}
          </Button>
        }
        severity="info"
      >
        {t('blueprintVisual.layout.unreadable')}
      </Alert>
    );

  // Known once the root is; the check only tells TypeScript so.
  if (!saved) return null;
  const order = { ...saved, lists: dragged ?? saved.lists };
  const placed = placedFields(root);
  const unplaced = blueprint.attributes.filter(
    (attribute) => isPlaceable(attribute) && !placed.has(attribute.code),
  );
  const appendTo = appendListPath(root.type, root.groups?.length ?? 0);
  const select = onFocusBlock;
  const restructure = (next: string) => {
    select(undefined);
    onChange(next);
  };
  const selected = focusedBlock && pathId(focusedBlock);
  const rootSelected = selected === pathId(root.path);

  return (
    <LayoutEditorContext
      value={{
        addField: setAddingTo,
        addIncoming: (listPath, count) =>
          setAddingIncoming({ count, listPath }),
        attributes,
        blueprintCode: blueprint.code,
        catalogue,
        definition,
        disabled,
        moveTo: setMoving,
        order,
        onChange,
        restructure,
        select,
        selected,
        announced,
      }}
    >
      <Stack spacing={2}>
        {unplaced.length > 0 && (
          <Box>
            <Typography sx={{ fontWeight: 'fontWeightBold' }} variant="body2">
              {t('blueprintVisual.layout.unplaced')}
            </Typography>
            <Typography color="textSecondary" sx={{ mb: 1 }} variant="body2">
              {t('blueprintVisual.layout.unplacedDescription')}
            </Typography>
            <Stack direction="row" sx={{ flexWrap: 'wrap', gap: 1 }}>
              {unplaced.map((attribute) => (
                <Chip
                  disabled={disabled || !appendTo}
                  icon={<PlusIcon aria-hidden size={compactIconSize} />}
                  key={attribute.code}
                  label={attributeLabel(attribute)}
                  onClick={() =>
                    appendTo &&
                    onChange(
                      insertBlock(definition, appendTo, blockFor(attribute)),
                    )
                  }
                  title={t('blueprintVisual.layout.place', {
                    attribute: attributeLabel(attribute),
                  })}
                  variant="outlined"
                />
              ))}
            </Stack>
          </Box>
        )}

        <Paper sx={{ p: 1.5 }} variant="outlined">
          <Stack
            direction="row"
            spacing={1}
            sx={{
              alignItems: 'center',
              justifyContent: 'space-between',
              mb: 1,
            }}
          >
            <Typography color="textSecondary" variant="body2">
              {t(blockTypeLabelKey(root.type))}
            </Typography>
            <Button
              aria-expanded={rootSelected}
              onClick={() => select(rootSelected ? undefined : root.path)}
              size="small"
            >
              {rootSelected
                ? t('blueprintVisual.layout.hideSettings')
                : t('blueprintVisual.layout.showSettings')}
            </Button>
          </Stack>
          {rootSelected && (
            <Box sx={{ mb: 2 }}>
              <BlockSettings block={root} isRoot />
            </Box>
          )}
          <DragDropProvider
            modifiers={verticalOnly}
            onDragEnd={(event) => {
              const lists = draggedRef.current;
              showDragged(undefined);
              const { source } = event.operation;
              if (event.canceled || !lists || !source) return;
              // Where the block was before the drag, and where it is now.
              const id = String(source.id);
              const from = locateBlock(saved.lists, id);
              const to = locateBlock(lists, id);
              if (!from || !to) return;
              if (from.list === to.list && from.index === to.index) return;
              const fromPath = order.paths.get(from.list);
              const toPath = order.paths.get(to.list);
              if (!fromPath || !toPath) return;
              restructure(
                moveBlock(
                  definition,
                  [...fromPath, from.index],
                  toPath,
                  to.index,
                ),
              );
            }}
            onDragOver={(event) =>
              showDragged(move(draggedRef.current ?? order.lists, event))
            }
            onDragStart={() => showDragged(order.lists)}
            plugins={plugins}
          >
            <ContainerBody block={root} />
          </DragDropProvider>
        </Paper>
      </Stack>

      {moving && (
        <MoveBlockDialog
          block={moving}
          onClose={() => setMoving(undefined)}
          onMove={(list, count) => {
            restructure(moveBlock(definition, moving.path, list, count));
            setMoving(undefined);
          }}
          root={root}
        />
      )}
      {addingTo && (
        <AddFieldDialog
          blueprint={blueprint}
          onAdd={(code) => {
            const attribute = attributes.get(code);
            if (attribute)
              onChange(insertBlock(definition, addingTo, blockFor(attribute)));
            setAddingTo(undefined);
          }}
          onClose={() => setAddingTo(undefined)}
          placed={placed}
        />
      )}
      {addingIncoming && (
        <AddIncomingDialog
          blueprintCode={blueprint.code}
          catalogue={catalogue}
          onAdd={(relationship) => {
            const { count, listPath } = addingIncoming;
            onChange(
              insertBlock(definition, listPath, {
                label:
                  catalogue.get(relationship.sourceBlueprint)?.name ??
                  relationship.sourceBlueprint,
                relationships: [relationship],
                type: viewBlockTypes.incomingRelationshipList,
              }),
            );
            setAddingIncoming(undefined);
            // The new list opens for its label and display.
            select([...listPath, count]);
          }}
          onClose={() => setAddingIncoming(undefined)}
        />
      )}
    </LayoutEditorContext>
  );
};
