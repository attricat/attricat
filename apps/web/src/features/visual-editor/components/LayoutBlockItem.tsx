import { useSortable } from '@dnd-kit/react/sortable';
import {
  Alert,
  Box,
  Button,
  Checkbox,
  Chip,
  Divider,
  FormControlLabel,
  IconButton,
  Menu,
  MenuItem,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import {
  ArrowDownIcon,
  ArrowUpIcon,
  EllipsisIcon,
  FolderInputIcon,
  FolderOutputIcon,
  GripVerticalIcon,
  MoveIcon,
  PlusIcon,
  Trash2Icon,
  UngroupIcon,
} from 'lucide-react';
import { createElement, useId, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { ActionMenuItem } from '../../../components/ActionMenuItem';
import { compactIconSize } from '../../../components/iconSizes';
import { LabeledIconButton } from '../../../components/LabeledIconButton';
import { lexiconText } from '../../lexicon/lexicon';
import { DEFAULT_GRID_COLUMNS, MAX_GRID_COLUMNS } from '../../views/constants';
import { viewBlockTypes } from '../../views/schemas';
import { fieldKinds } from '../constants';
import {
  addGroup,
  insertBlock,
  moveBlock,
  moveGroup,
  recordHeadingComponent,
  removeBlock,
  removeGroup,
  renameGroup,
  setBlockSettings,
  unwrapBlock,
  wrapBlock,
} from '../layoutEdits';
import {
  addableBlockTypes,
  blockIcon,
  blockTypeLabelKey,
  childListPath,
  firstListOf,
  textDisplayComponents,
  textDisplays,
  wrappingTypes,
} from '../layoutBlocks';
import {
  isContainerType,
  isGroupContainerType,
  pathId,
  type BlockType,
  type LayoutBlock,
  type LayoutGroup,
  type LayoutPath,
} from '../layoutModel';
import { CommitTextField } from './CommitTextField';
import { useBlockTitle } from './useBlockTitle';
import { useLayoutEditor } from './layoutEditorContext';

/** The display control value of a field that uses none. */
const defaultDisplay = '';
/** The columns value of a grid that sets none. */
const defaultColumns = '';

/** Columns a grid can set. */
const gridColumnChoices = Array.from(
  { length: MAX_GRID_COLUMNS },
  (_, index) => index + 1,
);

/** What a new block of `type` says before its author changes it. */
const useNewBlock = () => {
  const { t } = useTranslation();
  return (type: BlockType) => ({
    groupLabel:
      type === viewBlockTypes.tabs
        ? t('blueprintVisual.layout.newTab')
        : t('blueprintVisual.layout.newSection'),
    text:
      type === viewBlockTypes.heading
        ? t('blueprintVisual.layout.newHeading')
        : type === viewBlockTypes.text
          ? t('blueprintVisual.layout.newText')
          : undefined,
    type,
  });
};

/** The menu that adds a block at the end of the list at `listPath`. */
const AddBlockButton = ({
  count,
  listPath,
}: {
  count: number;
  listPath: LayoutPath;
}) => {
  const { t } = useTranslation();
  const { addField, definition, disabled, onChange, select } =
    useLayoutEditor();
  const newBlock = useNewBlock();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const close = () => setAnchor(null);
  return (
    <>
      <Button
        aria-haspopup="menu"
        disabled={disabled}
        onClick={(event) => setAnchor(event.currentTarget)}
        size="small"
        startIcon={<PlusIcon aria-hidden size={compactIconSize} />}
        sx={{ alignSelf: 'flex-start' }}
      >
        {t('blueprintVisual.layout.add')}
      </Button>
      <Menu anchorEl={anchor} onClose={close} open={Boolean(anchor)}>
        <MenuItem
          onClick={() => {
            close();
            addField(listPath);
          }}
        >
          {t('blueprintVisual.layout.addField')}
        </MenuItem>
        <Divider />
        {addableBlockTypes.map((type) => (
          <MenuItem
            key={type}
            onClick={() => {
              close();
              onChange(insertBlock(definition, listPath, newBlock(type)));
              // A new heading or text opens for its words.
              if (
                type === viewBlockTypes.heading ||
                type === viewBlockTypes.text
              )
                select([...listPath, count]);
            }}
          >
            {t(blockTypeLabelKey(type))}
          </MenuItem>
        ))}
      </Menu>
    </>
  );
};

/**
 * Identities for the blocks of a list that stay with each block when it
 * moves, as React and the drag and drop need: what a block shows, counted
 * among the list's blocks that show the same.
 */
const blockIds = (listId: string, blocks: readonly LayoutBlock[]) => {
  const seen = new Map<string, number>();
  return blocks.map((block) => {
    const shows = `${block.type}:${block.field ?? block.text ?? block.label ?? ''}`;
    const count = seen.get(shows) ?? 0;
    seen.set(shows, count + 1);
    return `${listId}|${shows}#${count}`;
  });
};

/** The blocks of one list, with a way to add more. */
export const BlockList = ({
  blocks,
  listPath,
}: {
  blocks: readonly LayoutBlock[];
  listPath: LayoutPath;
}) => {
  const { t } = useTranslation();
  const { lists } = useLayoutEditor();
  const listId = pathId(listPath);
  lists.set(listId, listPath);
  const ids = blockIds(listId, blocks);
  return (
    <Stack spacing={1}>
      {blocks.length === 0 ? (
        <Typography color="textSecondary" variant="body2">
          {t('blueprintVisual.layout.empty')}
        </Typography>
      ) : (
        <Stack component="ul" spacing={1} sx={{ m: 0, p: 0 }}>
          {blocks.map((block, index) => (
            <BlockItem
              block={block}
              count={blocks.length}
              index={index}
              id={ids[index]}
              key={ids[index]}
              listId={listId}
              listPath={listPath}
              previous={blocks[index - 1]}
            />
          ))}
        </Stack>
      )}
      <AddBlockButton count={blocks.length} listPath={listPath} />
    </Stack>
  );
};

/** One tab or accordion section: its label, its blocks and its menu. */
const GroupItem = ({
  container,
  count,
  group,
  index,
}: {
  container: LayoutBlock;
  count: number;
  group: LayoutGroup;
  index: number;
}) => {
  const { t } = useTranslation();
  const { definition, disabled, onChange } = useLayoutEditor();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const close = () => setAnchor(null);
  const label = lexiconText(group.label) || t('blueprintVisual.layout.unnamed');
  return (
    <Box
      sx={{
        border: 1,
        borderColor: 'divider',
        borderRadius: 1,
        p: 1.5,
      }}
    >
      <Stack direction="row" spacing={1} sx={{ alignItems: 'center', mb: 1 }}>
        <CommitTextField
          disabled={disabled}
          label={
            container.type === viewBlockTypes.tabs
              ? t('blueprintVisual.layout.tabLabel')
              : t('blueprintVisual.layout.sectionLabel')
          }
          onCommit={(value) =>
            onChange(renameGroup(definition, container.path, index, value))
          }
          size="small"
          sx={{ flexGrow: 1 }}
          value={group.label}
        />
        <LabeledIconButton
          aria-haspopup="menu"
          disabled={disabled}
          label={t('blueprintVisual.list.actions', { item: label })}
          onClick={(event) => setAnchor(event.currentTarget)}
          size="small"
        >
          <EllipsisIcon aria-hidden size={compactIconSize} />
        </LabeledIconButton>
        <Menu anchorEl={anchor} onClose={close} open={Boolean(anchor)}>
          <ActionMenuItem
            disabled={index === 0}
            icon={ArrowUpIcon}
            onClick={() => {
              close();
              onChange(moveGroup(definition, container.path, index, index - 1));
            }}
          >
            {t('blueprintVisual.attributes.moveUp')}
          </ActionMenuItem>
          <ActionMenuItem
            disabled={index === count - 1}
            icon={ArrowDownIcon}
            onClick={() => {
              close();
              onChange(moveGroup(definition, container.path, index, index + 1));
            }}
          >
            {t('blueprintVisual.attributes.moveDown')}
          </ActionMenuItem>
          <ActionMenuItem
            icon={Trash2Icon}
            onClick={() => {
              close();
              onChange(removeGroup(definition, container.path, index));
            }}
            tone="destructive"
          >
            {t('blueprintVisual.attributes.remove')}
          </ActionMenuItem>
        </Menu>
      </Stack>
      <BlockList blocks={group.blocks} listPath={childListPath(group.path)} />
    </Box>
  );
};

/** The blocks of a container: its list, or its groups and a way to add one. */
export const ContainerBody = ({ block }: { block: LayoutBlock }) => {
  const { t } = useTranslation();
  const { definition, disabled, onChange } = useLayoutEditor();
  if (block.blocks)
    return (
      <BlockList blocks={block.blocks} listPath={childListPath(block.path)} />
    );
  if (!block.groups) return null;
  const tabs = block.type === viewBlockTypes.tabs;
  return (
    <Stack spacing={1}>
      {block.groups.map((group, index) => (
        <GroupItem
          container={block}
          count={block.groups?.length ?? 0}
          group={group}
          index={index}
          key={pathId(group.path)}
        />
      ))}
      <Button
        disabled={disabled}
        onClick={() =>
          onChange(
            addGroup(
              definition,
              block.path,
              tabs
                ? t('blueprintVisual.layout.newTab')
                : t('blueprintVisual.layout.newSection'),
            ),
          )
        }
        size="small"
        startIcon={<PlusIcon aria-hidden size={compactIconSize} />}
        sx={{ alignSelf: 'flex-start' }}
      >
        {tabs
          ? t('blueprintVisual.layout.addTab')
          : t('blueprintVisual.layout.addSection')}
      </Button>
    </Stack>
  );
};

/** The settings of a block that has any, shown when it is selected. */
export const BlockSettings = ({
  block,
  isRoot = false,
}: {
  block: LayoutBlock;
  isRoot?: boolean;
}) => {
  const { t } = useTranslation();
  const { attributes, definition, disabled, onChange } = useLayoutEditor();
  const change = (settings: Parameters<typeof setBlockSettings>[2]) =>
    onChange(setBlockSettings(definition, block.path, settings));
  const attribute =
    block.field === undefined ? undefined : attributes.get(block.field);
  const settings: ReactNode[] = [];
  if (
    block.type === viewBlockTypes.field &&
    attribute?.kind === fieldKinds.text &&
    (block.component === undefined ||
      textDisplayComponents.includes(block.component))
  )
    settings.push(
      <TextField
        disabled={disabled}
        key="display"
        label={t('blueprintVisual.layout.display')}
        onChange={(event) => change({ component: event.target.value || null })}
        select
        size="small"
        value={block.component ?? defaultDisplay}
      >
        <MenuItem value={defaultDisplay}>
          {t('blueprintVisual.layout.displays.default')}
        </MenuItem>
        {Object.entries(textDisplays).map(([name, id]) => (
          <MenuItem key={id} value={id}>
            {t(`blueprintVisual.layout.displays.${name}`)}
          </MenuItem>
        ))}
      </TextField>,
    );
  if (
    block.type === viewBlockTypes.heading ||
    block.type === viewBlockTypes.text
  )
    settings.push(
      <CommitTextField
        disabled={disabled}
        key="text"
        label={t('blueprintVisual.layout.text')}
        multiline={block.type === viewBlockTypes.text}
        onCommit={(text) => change({ text })}
        size="small"
        value={block.text ?? ''}
      />,
    );
  if (block.type === viewBlockTypes.incomingRelationshipList)
    settings.push(
      <CommitTextField
        disabled={disabled}
        key="label"
        label={t('blueprintVisual.layout.label')}
        onCommit={(label) => change({ label })}
        size="small"
        value={block.label ?? ''}
      />,
    );
  if (block.type === viewBlockTypes.grid)
    settings.push(
      <TextField
        disabled={disabled}
        key="columns"
        label={t('blueprintVisual.layout.columns')}
        onChange={(event) =>
          change({
            columns:
              event.target.value === defaultColumns
                ? null
                : Number(event.target.value),
          })
        }
        select
        size="small"
        value={block.columns ?? defaultColumns}
      >
        <MenuItem value={defaultColumns}>
          {t('blueprintVisual.layout.defaultColumns', {
            count: DEFAULT_GRID_COLUMNS,
          })}
        </MenuItem>
        {gridColumnChoices.map((count) => (
          <MenuItem key={count} value={count}>
            {count}
          </MenuItem>
        ))}
      </TextField>,
    );
  if (
    block.type === viewBlockTypes.stack &&
    !isRoot &&
    (block.component === undefined ||
      block.component === recordHeadingComponent)
  )
    settings.push(
      <FormControlLabel
        control={
          <Checkbox
            checked={block.component === recordHeadingComponent}
            disabled={disabled}
            onChange={(event) =>
              change({
                component: event.target.checked ? recordHeadingComponent : null,
              })
            }
            size="small"
          />
        }
        key="heading"
        label={t('blueprintVisual.layout.recordHeading')}
      />,
    );
  if (block.otherKeys.length > 0)
    settings.push(
      <Alert key="yaml" severity="info">
        {t('blueprintVisual.settings.advancedKeys', {
          keys: block.otherKeys.join(', '),
        })}
      </Alert>,
    );
  if (settings.length === 0)
    return (
      <Typography color="textSecondary" variant="body2">
        {t('blueprintVisual.layout.noSettings')}
      </Typography>
    );
  return <Stack spacing={2}>{settings}</Stack>;
};

/** The path of the block that holds the list at `listPath`. */
const ownerOf = (listPath: LayoutPath) =>
  isGroupListPath(listPath) ? listPath.slice(0, -3) : listPath.slice(0, -1);
const isGroupListPath = (listPath: LayoutPath) =>
  typeof listPath.at(-2) === 'number';

/** One block of a list: its row, settings and, for a container, its blocks. */
const BlockItem = ({
  block,
  count,
  id,
  index,
  listId,
  listPath,
  previous,
}: {
  block: LayoutBlock;
  count: number;
  /** A stable identity for dragging, which a move does not change. */
  id: string;
  index: number;
  listId: string;
  listPath: LayoutPath;
  /** The block before it, which it can move into. */
  previous?: LayoutBlock;
}) => {
  const { t } = useTranslation();
  const {
    attributes,
    definition,
    disabled,
    moveTo,
    onChange,
    select,
    selected,
    titles,
  } = useLayoutEditor();
  const pathKey = pathId(block.path);
  const { handleRef, isDragSource, ref } = useSortable({
    accept: listId,
    disabled,
    group: listId,
    id,
    index,
    type: listId,
  });
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const close = () => setAnchor(null);
  const title = useBlockTitle()(block);
  titles.set(id, title);
  const attribute =
    block.field === undefined ? undefined : attributes.get(block.field);
  const container = isContainerType(block.type);
  const open = selected === pathKey;
  const into = previous && firstListOf(previous);
  const owner = ownerOf(listPath);
  // The root's own list has nowhere further out to go.
  const outer = owner.length > 0 ? owner : undefined;
  const run = (edit: () => string) => {
    close();
    onChange(edit());
  };
  const typeName = t(blockTypeLabelKey(block.type), {
    defaultValue: block.type,
  });
  const settingsId = useId();

  return (
    <Box
      component="li"
      ref={ref}
      sx={{
        bgcolor: 'background.paper',
        border: 1,
        borderColor: open ? 'primary.main' : 'divider',
        borderRadius: 1,
        boxShadow: isDragSource ? 3 : 0,
        // Shadows barely show on dark paper, so outline the lifted row too.
        outline: (theme) =>
          isDragSource ? `1px solid ${theme.palette.divider}` : 'none',
        listStyle: 'none',
        position: 'relative',
        zIndex: isDragSource ? 1 : undefined,
      }}
    >
      <Stack
        direction="row"
        spacing={1}
        sx={{ alignItems: 'center', minHeight: 44, pl: 0.5, pr: 1 }}
      >
        <IconButton
          aria-label={t('blueprintVisual.list.drag', { item: title })}
          disabled={disabled}
          ref={handleRef}
          size="small"
          sx={{
            cursor: isDragSource ? 'grabbing' : 'grab',
            touchAction: 'none',
          }}
        >
          <GripVerticalIcon aria-hidden size={compactIconSize} />
        </IconButton>
        <Box sx={{ color: 'text.secondary', display: 'inline-flex' }}>
          {createElement(blockIcon(block, attribute), {
            'aria-hidden': true,
            size: compactIconSize,
          })}
        </Box>
        <Box
          aria-controls={settingsId}
          aria-expanded={open}
          component="button"
          onClick={() => select(open ? undefined : block.path)}
          sx={{
            all: 'unset',
            cursor: 'pointer',
            flexGrow: 1,
            minWidth: 0,
            py: 0.75,
            '&:focus-visible': {
              outline: (theme) => `2px solid ${theme.palette.primary.main}`,
              outlineOffset: 2,
            },
          }}
          type="button"
        >
          <Typography noWrap sx={{ fontWeight: 'fontWeightBold' }}>
            {title}
          </Typography>
          <Typography color="textSecondary" noWrap variant="caption">
            {block.field !== undefined
              ? `${typeName} · ${block.field}`
              : block.type === viewBlockTypes.grid
                ? t('blueprintVisual.layout.gridColumns', {
                    count: block.columns ?? DEFAULT_GRID_COLUMNS,
                  })
                : typeName}
          </Typography>
        </Box>
        {block.field !== undefined && !attribute && (
          <Chip
            color="warning"
            label={t('blueprintVisual.layout.unknownField')}
            size="small"
            variant="outlined"
          />
        )}
        {block.otherKeys.length > 0 && (
          <Chip
            label={t('blueprintVisual.views.inYaml')}
            size="small"
            variant="outlined"
          />
        )}
        <LabeledIconButton
          aria-haspopup="menu"
          disabled={disabled}
          label={t('blueprintVisual.list.actions', { item: title })}
          onClick={(event) => setAnchor(event.currentTarget)}
          size="small"
        >
          <EllipsisIcon aria-hidden size={compactIconSize} />
        </LabeledIconButton>
        <Menu anchorEl={anchor} onClose={close} open={Boolean(anchor)}>
          <ActionMenuItem
            disabled={index === 0}
            icon={ArrowUpIcon}
            onClick={() =>
              run(() => moveBlock(definition, block.path, listPath, index - 1))
            }
          >
            {t('blueprintVisual.attributes.moveUp')}
          </ActionMenuItem>
          <ActionMenuItem
            disabled={index === count - 1}
            icon={ArrowDownIcon}
            onClick={() =>
              run(() => moveBlock(definition, block.path, listPath, index + 1))
            }
          >
            {t('blueprintVisual.attributes.moveDown')}
          </ActionMenuItem>
          {into && previous && (
            <ActionMenuItem
              icon={FolderInputIcon}
              onClick={() =>
                run(() =>
                  moveBlock(
                    definition,
                    block.path,
                    into,
                    previous.blocks?.length ??
                      previous.groups?.[0]?.blocks.length ??
                      0,
                  ),
                )
              }
            >
              {t('blueprintVisual.layout.moveInto', {
                block: t(blockTypeLabelKey(previous.type), {
                  defaultValue: previous.type,
                }),
              })}
            </ActionMenuItem>
          )}
          {outer && (
            <ActionMenuItem
              icon={FolderOutputIcon}
              onClick={() =>
                run(() =>
                  moveBlock(
                    definition,
                    block.path,
                    outer.slice(0, -1),
                    Number(outer.at(-1)) + 1,
                  ),
                )
              }
            >
              {t('blueprintVisual.layout.moveOut')}
            </ActionMenuItem>
          )}
          <ActionMenuItem
            icon={MoveIcon}
            onClick={() => {
              close();
              moveTo(block);
            }}
          >
            {t('blueprintVisual.layout.moveTo')}
          </ActionMenuItem>
          <Divider />
          {wrappingTypes.map((type) => (
            <MenuItem
              key={type}
              onClick={() =>
                run(() =>
                  wrapBlock(
                    definition,
                    block.path,
                    type,
                    isGroupContainerType(type)
                      ? type === viewBlockTypes.tabs
                        ? t('blueprintVisual.layout.newTab')
                        : t('blueprintVisual.layout.newSection')
                      : undefined,
                  ),
                )
              }
            >
              {t(`blueprintVisual.layout.wrapIn.${type}`)}
            </MenuItem>
          ))}
          {container && (
            <ActionMenuItem
              icon={UngroupIcon}
              onClick={() => run(() => unwrapBlock(definition, block.path))}
            >
              {t('blueprintVisual.layout.unwrap')}
            </ActionMenuItem>
          )}
          <Divider />
          <ActionMenuItem
            icon={Trash2Icon}
            onClick={() => {
              close();
              if (open) select(undefined);
              onChange(removeBlock(definition, block.path));
            }}
            tone="destructive"
          >
            {t('blueprintVisual.attributes.remove')}
          </ActionMenuItem>
        </Menu>
      </Stack>
      {open && (
        <Box
          id={settingsId}
          sx={{ borderTop: 1, borderColor: 'divider', px: 2, py: 1.5 }}
        >
          <BlockSettings block={block} />
        </Box>
      )}
      {container && (
        <Box sx={{ borderTop: 1, borderColor: 'divider', p: 1.5, pl: 3 }}>
          <ContainerBody block={block} />
        </Box>
      )}
    </Box>
  );
};
