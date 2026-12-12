import { z } from 'zod';
import { personName } from '../../components/personName';
import { principalKinds, PRINCIPAL_SCHEMA_KEY } from './constants';
import {
  principalConfigurationSchema,
  type Directory,
  type DirectoryTeam,
  type DirectoryUser,
  type PrincipalConfiguration,
  type PrincipalKind,
} from './schemas';
import { stringAttributeConfiguration } from '../records/attributeConfiguration';

/** Separates a principal reference's kind from its id (`user:<uuid>`). */
const referenceSeparator = ':';
const referenceSchema = z
  .string()
  .transform((value) => value.split(referenceSeparator))
  .pipe(z.tuple([z.enum(principalKinds), z.uuid()]));

/** The assignment configuration of a string attribute, if it has one. */
export const principalConfiguration = stringAttributeConfiguration(
  PRINCIPAL_SCHEMA_KEY,
  principalConfigurationSchema,
);

type PrincipalReference = { kind: PrincipalKind; id: string };

/** Parses the stored form, `user:<uuid>` or `team:<uuid>`. */
export const parsePrincipalReference = (
  value: unknown,
): PrincipalReference | undefined => {
  const reference = referenceSchema.safeParse(value);
  if (!reference.success) return undefined;
  const [kind, id] = reference.data;
  return { kind, id };
};

export const principalReference = (kind: PrincipalKind, id: string) =>
  `${kind}${referenceSeparator}${id}`;

export const userLabel = (user: DirectoryUser) =>
  personName(user.display_name, user.email);

type ResolvedPrincipal =
  | { kind: 'user'; user: DirectoryUser; label: string }
  | { kind: 'team'; team: DirectoryTeam; label: string };

const userPrincipal = (user: DirectoryUser): ResolvedPrincipal => ({
  kind: principalKinds.user,
  user,
  label: userLabel(user),
});

const teamPrincipal = (team: DirectoryTeam): ResolvedPrincipal => ({
  kind: principalKinds.team,
  team,
  label: team.name,
});

/** Looks up a stored reference; `undefined` when the directory lacks it. */
export const resolvePrincipal = (
  directory: Directory | undefined,
  value: unknown,
): ResolvedPrincipal | undefined => {
  const reference = parsePrincipalReference(value);
  if (!reference || !directory) return undefined;
  if (reference.kind === principalKinds.user) {
    const user = directory.users.find((item) => item.id === reference.id);
    return user && userPrincipal(user);
  }
  const team = directory.teams.find((item) => item.id === reference.id);
  return team && teamPrincipal(team);
};

/** Whether a directory entry can be newly assigned. */
export const isAssignable = (principal: ResolvedPrincipal) =>
  principal.kind === principalKinds.user
    ? principal.user.active
    : !principal.team.deleted;

type PrincipalOption = { value: string; principal: ResolvedPrincipal };

/**
 * Every directory entry of the configured kinds, including former members and
 * deleted teams (for example, to filter by past assignments).
 */
export const directoryOptions = (
  directory: Directory | undefined,
  config: PrincipalConfiguration,
): PrincipalOption[] => {
  if (!directory) return [];
  const users = config.kinds.includes(principalKinds.user)
    ? directory.users.map((user) => ({
        value: principalReference(principalKinds.user, user.id),
        principal: userPrincipal(user),
      }))
    : [];
  const teams = config.kinds.includes(principalKinds.team)
    ? directory.teams.map((team) => ({
        value: principalReference(principalKinds.team, team.id),
        principal: teamPrincipal(team),
      }))
    : [];
  return [...users, ...teams];
};

/** Active users and existing teams of the configured kinds. */
export const assignableOptions = (
  directory: Directory | undefined,
  config: PrincipalConfiguration,
): PrincipalOption[] =>
  directoryOptions(directory, config).filter((option) =>
    isAssignable(option.principal),
  );
