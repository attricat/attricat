import { lazyComponent } from '../../components/lazyComponent';

/**
 * `ExplorerRecordPanel`, loaded when a result is first pointed at or opened:
 * the record preview brings the field editors, the YAML parser and dnd-kit,
 * which the results do not need.
 */
export const LazyExplorerRecordPanel = lazyComponent(
  () => import('./ExplorerRecordPanel'),
  'ExplorerRecordPanel',
);
