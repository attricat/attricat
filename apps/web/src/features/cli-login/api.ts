import { request } from '../../api/request';
import { cliLoginDecidedSchema, cliLoginRequestSchema } from './schemas';

const requestPath = (userCode: string) =>
  `/api/auth/cli-login/requests/${encodeURIComponent(userCode)}`;

export const fetchCliLogin = (userCode: string) =>
  request(requestPath(userCode), cliLoginRequestSchema);

export const approveCliLogin = (userCode: string) =>
  request(`${requestPath(userCode)}/approve`, cliLoginDecidedSchema, {
    method: 'POST',
  });

export const denyCliLogin = (userCode: string) =>
  request(`${requestPath(userCode)}/deny`, cliLoginDecidedSchema, {
    method: 'POST',
  });
