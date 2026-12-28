import { ExtensionActionMenuItems } from '../extensions/ExtensionActions';
import type { PaletteSurface } from '../extensions/actionPaletteStore';

/**
 * Selection-scoped bulk actions as items of the selection's actions menu.
 * `surface` is undefined unless all of the selection is from one revision.
 */
export const ExplorerBulkExtensionActions = ({
  surface,
}: {
  surface: PaletteSurface | undefined;
}) => (surface ? <ExtensionActionMenuItems {...surface} /> : null);
