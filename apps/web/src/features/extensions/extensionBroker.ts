import type { QueryClient } from '@tanstack/react-query';
import { z } from 'zod';
import { apiErrorText, errorMessage } from '../../api/errors';
import { retryWhileScanning } from '../../api/fileScanWait';
import { requestText } from '../../api/request';
import { toast } from '../../components/toast';
import {
  cancelExtensionRun,
  extensionRunArtifactUrl,
  getExtensionRun,
  listExtensionRuns,
  startExtensionRun,
  uploadExtensionRunInput,
} from '../extension-runs/api';
import { extensionRunScopes } from '../extension-runs/constants';
import { accessTargetKinds, capabilities } from '../auth/capabilities';
import { fetchCanOn } from '../auth/useCan';
import { lexiconText } from '../lexicon/lexicon';
import { attributeLabel } from '../records/recordDisplay';
import {
  blueprintByCodeOptions,
  currentBlueprintOptions,
} from '../records/queryOptions';
import type { RecordSearchScope } from '../records/api';
import type { BlueprintWithAttributes } from '../records/schemas';
import { parseActionContext } from './actions';
import {
  extensionCommand,
  extensionCommandRequestSchema,
  extensionStorage,
  extensionStorageRequestSchema,
  type ExtensionContribution,
} from './api';
import {
  blueprintRevisionPathPattern,
  attricatReadPathPattern,
  controlCharacterRanges,
  extensionBrokerMethods,
  extensionCapabilities,
  extensionMessageTypes,
  extensionProtocolErrors,
  extensionStorageMethodPrefix,
  extensionStorageOperations,
  maximumExtensionRequestBytes,
  maximumExtensionResponseBytes,
  maximumExtensionCommandIdLength,
  maximumNotificationMessageLength,
  notificationSeverities,
  maximumExtensionStorageKeyBytes,
  maximumOperationIdempotencyKeyLength,
  operationIdempotencyKeyPattern,
  contributionIdPattern,
  operationMethodPrefix,
  contributionKinds,
  extensionOutlets,
  blueprintCodePattern,
  maximumRecordPickerBlueprintCodeLength,
  maximumPickerTitleLength,
  maximumDescribedErrors,
} from './constants';
import { pickFile } from './pickFile';
import { pickerKinds, usePickerStore } from './pickerStore';
import { refreshCurrentRecord } from './refreshRecord';
import { runSelection } from './runSelection';
import { recordTabKey, type ExtensionRecordTabKey } from './recordTabs';
import { jsonByteLength, utf8ByteLength } from './utf8';

type FrameContext = Record<string, unknown>;

const notificationSchema = z
  .object({
    message: z.string().trim().min(1).max(maximumNotificationMessageLength),
    severity: z.enum(notificationSeverities).optional(),
  })
  .strict();
const navigationSchema = z
  .object({
    record_id: z.uuid(),
    /** One of the calling extension's own record tab contributions. */
    tab: z.string().regex(contributionIdPattern).optional(),
  })
  .strict();
const runReferenceSchema = z.object({ run_id: z.uuid() }).strict();
const artifactReferenceSchema = z
  .object({ run_id: z.uuid(), artifact_id: z.uuid() })
  .strict();
const startOperationSchema = z
  .object({
    operation_id: z.string().min(1).max(maximumExtensionCommandIdLength),
    input: z.record(z.string(), z.unknown()),
    idempotency_key: z
      .string()
      .min(1)
      .max(maximumOperationIdempotencyKeyLength)
      .regex(operationIdempotencyKeyPattern),
    /** A file `files.pick` uploaded, for the run to read. */
    input_file_id: z.uuid().optional(),
    /** Run on the search the dialog was opened for, not its records. */
    search: z.boolean().optional(),
    /** False when the dialog itself shows the run's progress and outcome. */
    announce: z.boolean().optional(),
  })
  .strict();
/** Errors a run reported, in the shape the API reports them. */
const describeErrorsSchema = z
  .object({
    errors: z
      .array(
        z.object({
          code: z.string().min(1),
          message: z.string(),
          details: z.unknown().optional(),
        }),
      )
      .max(maximumDescribedErrors),
  })
  .strict();
const attricatReadSchema = z
  .object({ path: z.string().regex(attricatReadPathPattern) })
  .strict();

const recordPickSchema = z
  .object({
    title: z.string().trim().min(1).max(maximumPickerTitleLength).optional(),
    blueprint: z
      .string()
      .max(maximumRecordPickerBlueprintCodeLength)
      .regex(blueprintCodePattern)
      .optional(),
    context: z.boolean().optional(),
  })
  .strict();

const blueprintPickSchema = z
  .object({
    title: z.string().trim().min(1).max(maximumPickerTitleLength).optional(),
  })
  .strict();

const blueprintGetSchema = z.object({ id: z.uuid() }).strict();

const isControlCharacter = (character: string) => {
  const code = character.charCodeAt(0);
  return (
    code <= controlCharacterRanges.c0End ||
    (code >= controlCharacterRanges.c1Start &&
      code <= controlCharacterRanges.c1End)
  );
};

const validStorageKey = (key: string) =>
  key.length > 0 &&
  key === key.trim() &&
  utf8ByteLength(key) <= maximumExtensionStorageKeyBytes &&
  ![...key].some(isControlCharacter);

export const validateStorageRequest = (payload: unknown) => {
  const request = extensionStorageRequestSchema.parse(payload);
  const keys = [
    'key' in request ? request.key : undefined,
    'prefix' in request ? request.prefix : undefined,
    'cursor' in request ? request.cursor : undefined,
  ];
  if (keys.some((key) => key !== undefined && !validStorageKey(key)))
    throw new Error(extensionProtocolErrors.invalidStorageKey);
  if (
    request.operation === 'set' &&
    jsonByteLength(request.value) > maximumExtensionRequestBytes
  )
    throw new Error(extensionProtocolErrors.storageValueTooLarge);
  if (jsonByteLength(request) > maximumExtensionRequestBytes)
    throw new Error(extensionProtocolErrors.storageRequestTooLarge);
  return request;
};

type BrokerRequest = { method: unknown; payload: unknown };

export type BrokerDependencies = {
  contribution: ExtensionContribution;
  /** The context the frame was started with; it scopes blueprint reads. */
  initialContext: FrameContext;
  /** Reads the latest host context when the request is handled. */
  currentContext: () => FrameContext;
  navigateToRecord: (
    recordId: string,
    tab?: ExtensionRecordTabKey,
  ) => Promise<void>;
  queryClient: QueryClient;
  /** The search the action that opened a dialog was chosen for. */
  actionSearch?: RecordSearchScope;
  closeActionDialog: () => void;
  /** Lets the host track a run after the source frame unmounts. */
  onRunStarted: (runId: string, recordIds: readonly string[]) => void;
  downloadArtifact: (url: string) => void;
};

const holds = (contribution: ExtensionContribution, capability: string) =>
  contribution.capabilities.includes(capability);

const payloadObject = (payload: unknown) => payload as Record<string, unknown>;

const handleStorage = async (
  operation: string,
  payload: unknown,
  { contribution }: BrokerDependencies,
) => {
  if (!(extensionStorageOperations as readonly string[]).includes(operation))
    throw new Error(extensionProtocolErrors.storageRequestDenied);
  const request = validateStorageRequest({
    ...payloadObject(payload),
    operation,
  });
  return extensionStorage(
    contribution.extension_id,
    contribution.id,
    contribution.release_id,
    request,
  );
};

const handleCommand = async (
  payload: unknown,
  { contribution }: BrokerDependencies,
) => {
  const command = extensionCommandRequestSchema.parse({
    ...payloadObject(payload),
    release_id: contribution.release_id,
  });
  if (jsonByteLength(command.payload) > maximumExtensionRequestBytes)
    throw new Error(extensionProtocolErrors.commandPayloadTooLarge);
  return extensionCommand(contribution.extension_id, contribution.id, command);
};

const handleAttricatRead = async (
  payload: unknown,
  { initialContext }: BrokerDependencies,
) => {
  const { path } = attricatReadSchema.parse(payload);
  const revision = path.match(blueprintRevisionPathPattern);
  if (
    revision &&
    (initialContext.blueprint_id !== revision[1] ||
      String(initialContext.blueprint_version) !== revision[2])
  )
    throw new Error(extensionProtocolErrors.blueprintRevisionOutsideContext);
  const text = await requestText(path);
  if (utf8ByteLength(text) > maximumExtensionResponseBytes)
    throw new Error(extensionProtocolErrors.attricatResponseTooLarge);
  return JSON.parse(text) as unknown;
};

/**
 * The blueprint a record picker is restricted to. It must exist and be one
 * whose records the person may read, so the call is refused instead of
 * opening an empty picker.
 */
const readablePickerBlueprint = async (
  queryClient: QueryClient,
  code: string,
) => {
  const blueprint = await queryClient
    .fetchQuery(blueprintByCodeOptions(code))
    .then(({ blueprint }) => blueprint)
    .catch(() => undefined);
  if (
    !blueprint ||
    !(await fetchCanOn(
      queryClient,
      capabilities.recordsRead,
      accessTargetKinds.blueprint,
      blueprint.id,
    ))
  )
    throw new Error(extensionProtocolErrors.blueprintUnavailable);
  return { id: blueprint.id, code: blueprint.code, name: blueprint.name };
};

/**
 * Asks the person to choose one record in the host's picker. Everything the
 * picker shows is read in the person's own session.
 */
const handleRecordPick = (
  payload: unknown,
  { queryClient }: BrokerDependencies,
) => {
  const request = recordPickSchema.parse(payload ?? {});
  return usePickerStore.getState().pick(async () => ({
    kind: pickerKinds.record,
    title: request.title,
    blueprint: request.blueprint
      ? await readablePickerBlueprint(queryClient, request.blueprint)
      : undefined,
    context: request.context ?? false,
  }));
};

/**
 * Asks the person for a file and uploads it for one of the extension's runs.
 * The dialog learns its name and size, never what it holds. Answers null when
 * the person cancels.
 */
const handleFilePick = async ({ contribution }: BrokerDependencies) => {
  if (
    contribution.outlet !== extensionOutlets.actionDialog ||
    !contribution.accepts.length
  )
    throw new Error(extensionProtocolErrors.requestDenied);
  const chosen = await pickFile(contribution.accepts);
  if (!chosen) return null;
  try {
    const { file } = await uploadExtensionRunInput(
      contribution.extension_id,
      contribution.id,
      chosen,
    );
    return { id: file.id, name: chosen.name, byte_size: chosen.size };
  } catch (error) {
    // The frame hears only that it failed; the person can act on why.
    if (error instanceof Error) toast.error(errorMessage(error));
    throw error;
  }
};

/**
 * Asks the person to choose one blueprint in the host's picker. It offers
 * only blueprints whose records the person may read, read in their session.
 */
const handleBlueprintPick = (payload: unknown) => {
  const request = blueprintPickSchema.parse(payload ?? {});
  return usePickerStore.getState().pick(async () => ({
    kind: pickerKinds.blueprint,
    title: request.title,
  }));
};

/**
 * What `blueprints.get` tells an extension about a blueprint: who it is and
 * the attributes a record of its current revision can hold, with names and
 * descriptions as Attricat shows them to this person. The definition, views
 * and rules stay with the host.
 */
const blueprintSummary = ({
  blueprint,
  attributes,
}: BlueprintWithAttributes) => ({
  id: blueprint.id,
  code: blueprint.code,
  name: lexiconText(blueprint.name),
  version: blueprint.version,
  attributes: attributes.map((attribute) => ({
    code: attribute.code,
    name: attributeLabel(attribute),
    description: attribute.description
      ? lexiconText(attribute.description)
      : null,
    value_type: attribute.value_type,
    cardinality: attribute.cardinality ?? null,
    context_editable: attribute.context_editable ?? null,
  })),
});

/**
 * A blueprint's current published revision, for one whose records the person
 * may read. The ID is one the extension was given: by a picker, in a record
 * it read, or kept from before. It cannot list blueprints.
 */
const handleBlueprintGet = async (
  payload: unknown,
  { queryClient }: BrokerDependencies,
) => {
  const { id } = blueprintGetSchema.parse(payload);
  if (
    !(await fetchCanOn(
      queryClient,
      capabilities.recordsRead,
      accessTargetKinds.blueprint,
      id,
    ))
  )
    throw new Error(extensionProtocolErrors.blueprintUnavailable);
  // The server also needs `blueprints.read` on it, and has no unpublished one.
  const current = await queryClient
    .fetchQuery(currentBlueprintOptions(id))
    .catch(() => undefined);
  if (!current) throw new Error(extensionProtocolErrors.blueprintUnavailable);
  return blueprintSummary(current);
};

/**
 * The records a frame may act on: only an action dialog has them, captured
 * from the action that opened it.
 */
const frameSelection = ({
  contribution,
  currentContext,
}: BrokerDependencies) => {
  if (contribution.outlet !== extensionOutlets.actionDialog)
    throw new Error(extensionProtocolErrors.selectionUnavailable);
  const selection = parseActionContext(currentContext());
  if (!selection) throw new Error(extensionProtocolErrors.selectionUnavailable);
  return selection;
};

/**
 * Reads a run only when the signed-in user started it for the calling
 * extension. The `own` scope makes the server refuse other users' runs even
 * for an operator; the client checks again.
 */
const ownRun = async (runId: string, { contribution }: BrokerDependencies) => {
  const run = await getExtensionRun(runId, extensionRunScopes.own);
  if (run.extension_id !== contribution.extension_id || !run.initiated_by_me)
    throw new Error(extensionProtocolErrors.requestDenied);
  return run;
};

const handleOperation = async (
  method: string,
  payload: unknown,
  dependencies: BrokerDependencies,
) => {
  const { contribution } = dependencies;
  const can = (capability: string) => holds(contribution, capability);
  if (
    method === extensionBrokerMethods.operationsStart &&
    can(extensionCapabilities.operationsStart)
  ) {
    const selection = frameSelection(dependencies);
    const request = startOperationSchema.parse(payload);
    if (jsonByteLength(request.input) > maximumExtensionRequestBytes)
      throw new Error(extensionProtocolErrors.operationInputTooLarge);
    const { actionSearch } = dependencies;
    if (request.search && !actionSearch)
      throw new Error(extensionProtocolErrors.selectionUnavailable);
    // A new upload may still be checked for malware.
    const { run_id } = await retryWhileScanning(() =>
      startExtensionRun(contribution.extension_id, contribution.id, {
        release_id: contribution.release_id,
        operation_id: request.operation_id,
        input: request.input,
        idempotency_key: request.idempotency_key,
        selection: runSelection(
          selection,
          request.search ? actionSearch : undefined,
        ),
        ...(request.input_file_id && { input_file_id: request.input_file_id }),
      }),
    ).catch((error: unknown) => {
      // The frame hears only that it failed; the person can act on why.
      if (error instanceof Error) toast.error(errorMessage(error));
      throw error;
    });
    if (request.announce !== false)
      dependencies.onRunStarted(run_id, selection.record_ids);
    return { run_id };
  }
  if (
    method === extensionBrokerMethods.operationsList &&
    can(extensionCapabilities.operationsRead)
  )
    return listExtensionRuns(contribution.extension_id);
  if (
    method === extensionBrokerMethods.operationsGet &&
    can(extensionCapabilities.operationsRead)
  )
    return ownRun(runReferenceSchema.parse(payload).run_id, dependencies);
  if (
    method === extensionBrokerMethods.operationsCancel &&
    can(extensionCapabilities.operationsCancel)
  ) {
    const { run_id } = runReferenceSchema.parse(payload);
    // Not `ownRun`: its read is refused once the initiator loses access to a
    // selected record, which is when they most need to stop the run.
    await cancelExtensionRun(
      run_id,
      extensionRunScopes.own,
      contribution.extension_id,
    );
    return null;
  }
  if (
    method === extensionBrokerMethods.operationsDownload &&
    can(extensionCapabilities.operationsRead)
  ) {
    const { run_id, artifact_id } = artifactReferenceSchema.parse(payload);
    const run = await ownRun(run_id, dependencies);
    if (!run.artifacts.some((artifact) => artifact.id === artifact_id))
      throw new Error(extensionProtocolErrors.requestDenied);
    dependencies.downloadArtifact(
      extensionRunArtifactUrl(run_id, artifact_id, extensionRunScopes.own),
    );
    return null;
  }
  throw new Error(extensionProtocolErrors.requestDenied);
};

/**
 * Executes one frame request after checking the contribution's capabilities.
 * Resolves with the response data, or rejects when the request is denied or
 * fails; callers must never reveal the rejection reason to the frame.
 */
export const handleBrokerRequest = async (
  { method, payload }: BrokerRequest,
  dependencies: BrokerDependencies,
): Promise<unknown> => {
  const { contribution } = dependencies;
  const can = (capability: string) => holds(contribution, capability);
  if (typeof method !== 'string')
    throw new Error(extensionProtocolErrors.requestDenied);
  if (
    method === extensionBrokerMethods.navigate &&
    can(extensionCapabilities.navigation)
  ) {
    const detail = navigationSchema.parse(payload);
    await dependencies.navigateToRecord(
      detail.record_id,
      // Scoped to the caller, so a frame can only open its extension's tabs.
      detail.tab === undefined
        ? undefined
        : recordTabKey(contribution.extension_id, detail.tab),
    );
    return null;
  }
  if (method === extensionBrokerMethods.refresh) {
    await refreshCurrentRecord(
      dependencies.queryClient,
      contribution,
      dependencies.currentContext(),
      payload,
    );
    return null;
  }
  if (
    method === extensionBrokerMethods.notify &&
    can(extensionCapabilities.notification)
  ) {
    toast.show(notificationSchema.parse(payload));
    return null;
  }
  if (
    method === extensionBrokerMethods.recordsPick &&
    can(extensionCapabilities.recordsPick)
  )
    return handleRecordPick(payload, dependencies);
  if (
    method === extensionBrokerMethods.filesPick &&
    can(extensionCapabilities.filesUpload)
  )
    return handleFilePick(dependencies);
  if (
    method === extensionBrokerMethods.blueprintsPick &&
    can(extensionCapabilities.blueprintsPick)
  )
    return handleBlueprintPick(payload);
  if (
    method === extensionBrokerMethods.blueprintsGet &&
    can(extensionCapabilities.attricatRead)
  )
    return handleBlueprintGet(payload, dependencies);
  if (
    method.startsWith(extensionStorageMethodPrefix) &&
    can(extensionCapabilities.storage)
  )
    return handleStorage(
      method.slice(extensionStorageMethodPrefix.length),
      payload,
      dependencies,
    );
  if (
    method === extensionBrokerMethods.command &&
    // Panels are read-only, except the operator-only export mapping editor.
    (contribution.kind !== contributionKinds.panel ||
      contribution.outlet === extensionOutlets.exportMapping) &&
    can(extensionCapabilities.commands)
  )
    return handleCommand(payload, dependencies);
  if (
    method === extensionBrokerMethods.attricatRead &&
    can(extensionCapabilities.attricatRead)
  )
    return handleAttricatRead(payload, dependencies);
  if (
    method === extensionBrokerMethods.dialogClose &&
    contribution.outlet === extensionOutlets.actionDialog
  ) {
    dependencies.closeActionDialog();
    return null;
  }
  if (method === extensionBrokerMethods.errorsDescribe) {
    const { errors } = describeErrorsSchema.parse(payload);
    return { texts: errors.map(apiErrorText) };
  }
  if (method.startsWith(operationMethodPrefix))
    return handleOperation(method, payload, dependencies);
  throw new Error(extensionProtocolErrors.requestDenied);
};

/** Posts a broker response, denying any successful value that is too large. */
export const postBrokerResponse = (
  port: MessagePort,
  id: string,
  result: { ok: true; data: unknown } | { ok: false },
) => {
  const ok =
    result.ok && jsonByteLength(result.data) <= maximumExtensionResponseBytes;
  port.postMessage({
    type: extensionMessageTypes.response,
    id,
    ok,
    ...(ok && result.ok
      ? { data: result.data }
      : { error: extensionProtocolErrors.requestDenied }),
  });
};
