import { Accessibility, type Draggable, type Droppable } from '@dnd-kit/dom';
import { isSortable } from '@dnd-kit/react/sortable';
import type { TFunction } from 'i18next';

// `Accessibility.configure` is untyped, so take its options from the plugin.
type AccessibilityOptions = NonNullable<
  ConstructorParameters<typeof Accessibility>[1]
>;

/**
 * dnd-kit's plugins with its English announcements of raw IDs replaced: each
 * message gets what `describe` says about the dragged item and, for a list
 * that is reordered, its `position` and the list's `count`. `describe` may
 * give the item's own `count`, for items in several lists, and gets the ID of
 * what the item is over, for items dropped on a target.
 */
export const dragAnnouncementPlugins = ({
  count,
  describe,
  messages,
  t,
}: {
  /** How many items the reordered list has. */
  count?: number;
  describe: (id: string, targetId?: string) => Record<string, string>;
  messages: {
    cancel: string;
    end: string;
    instructions: string;
    over: string;
    start: string;
  };
  t: TFunction;
}) => {
  const announce = (
    key: string,
    { source, target }: { source: Draggable | null; target: Droppable | null },
  ) =>
    source
      ? t(key, {
          count,
          ...describe(
            String(source.id),
            target ? String(target.id) : undefined,
          ),
          position: isSortable(source) ? source.index + 1 : undefined,
        })
      : undefined;
  const options: AccessibilityOptions = {
    announcements: {
      dragstart: ({ operation }) => announce(messages.start, operation),
      dragover: ({ operation }) => announce(messages.over, operation),
      dragend: ({ operation, canceled }) =>
        announce(canceled ? messages.cancel : messages.end, operation),
    },
    screenReaderInstructions: { draggable: t(messages.instructions) },
  };
  const accessibility = Accessibility.configure(options);
  return <T>(defaults: T[]) =>
    defaults.map((plugin) =>
      plugin === Accessibility ? accessibility : plugin,
    );
};
