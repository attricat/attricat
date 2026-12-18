import { request } from '../../api/request';
import { workspaceUsagePath } from './constants';
import { workspaceUsageSchema } from './schemas';

/** The workspace's records and stored files against its limits. */
export const getWorkspaceUsage = () =>
  request(workspaceUsagePath, workspaceUsageSchema);
