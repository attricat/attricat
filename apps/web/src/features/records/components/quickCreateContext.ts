import { capabilities } from '../../auth/capabilities';
import { useCan } from '../../auth/useCan';

/**
 * Whether this editor may offer to create a linked record in place,
 * including from the quick form of a record being created that way.
 */
export const useCanQuickCreate = () => useCan(capabilities.recordsWrite);
