// Creates the load-test workspaces through the operator API, completes each
// owner's onboarding from the invitation email, issues a personal token, and
// loads a catalog through `POST /v1/records/batch`. Progress is kept in the
// state file, so an interrupted setup resumes where it stopped.
//
// Settings (environment): see docs/performance-validation.md.

import { mkdirSync, writeFileSync, renameSync } from "node:fs";
import { dirname } from "node:path";
import { randomUUID } from "node:crypto";
import {
  Client,
  HttpError,
  STATE_FILE,
  apiUrl,
  intSetting,
  pool,
  rng,
  setting,
  sleep,
} from "./lib.mjs";
import {
  BLUEPRINTS,
  DEFINITIONS,
  LINES_PER_RECEIPT,
  MAX_BATCH_OPERATIONS,
  RULE,
  WORKFLOWS,
  WORDS,
  categoryValues,
  itemValues,
  lineValues,
  receiptValues,
  sku,
} from "./catalog.mjs";

const config = {
  api: apiUrl(),
  operatorToken: setting("ATTRICAT_OPERATOR_TOKEN"),
  mailpit: setting("MAILPIT_UI_URL").replace(/\/$/, ""),
  workspaces: intSetting("LOADTEST_WORKSPACES", 200),
  smallItems: intSetting("LOADTEST_SMALL_ITEMS", 500),
  smallReceipts: intSetting("LOADTEST_SMALL_RECEIPTS", 50),
  largeItems: intSetting("LOADTEST_LARGE_ITEMS", 250_000),
  largeReceipts: intSetting("LOADTEST_LARGE_RECEIPTS", 25_000),
  concurrency: intSetting("LOADTEST_SETUP_CONCURRENCY", 8),
  // Writes in one workspace serialize on its relationship lock, so more
  // batches in flight only wait longer and hit the request time limit.
  largeConcurrency: intSetting("LOADTEST_LARGE_CONCURRENCY", 2),
  // Stops the large load after the chunk that crosses this many seconds;
  // 0 loads everything. Rerunning setup continues where it stopped.
  largeBudgetSeconds: intSetting("LOADTEST_LARGE_BUDGET_SECONDS", 0),
  ownerDomain: setting("LOADTEST_OWNER_DOMAIN", "example.test"),
  identifierDomain: setting("LOADTEST_IDENTIFIER_DOMAIN", "loadtest.example"),
  password: setting("LOADTEST_OWNER_PASSWORD", "Load-test-owner-password-2026"),
};

/** Sample IDs the run phase reads and updates, per workspace. */
const SAMPLE_IDS = { small: 200, large: 5_000 };
/** Root categories and children per root. */
const CATEGORY_SHAPE = { roots: 4, children: 4 };
const RECEIPTS_PER_BATCH = Math.floor(
  MAX_BATCH_OPERATIONS / (1 + LINES_PER_RECEIPT),
);
/** Statuses worth retrying: lock conflicts between concurrent batches. */
const RETRYABLE = new Set([409, 429, 500, 503]);
const MAX_ATTEMPTS = 8;
/** What setup and the run phase do with a workspace's token. */
const TOKEN_PERMISSIONS = [
  "records.read",
  "records.write",
  "blueprints.read",
  "blueprints.write",
  "blueprints.publish",
  "contexts.read",
  "rules.read",
  "rules.manage",
  "workflows.read",
  "workflows.manage",
];

const log = (...args) =>
  console.log(new Date().toISOString().slice(11, 19), ...args);

let state;
try {
  state = (await import("./lib.mjs")).loadState();
} catch {
  state = { api: config.api, workspaces: [] };
}

const save = () => {
  mkdirSync(dirname(STATE_FILE), { recursive: true });
  writeFileSync(`${STATE_FILE}.tmp`, JSON.stringify(state, null, 1));
  renameSync(`${STATE_FILE}.tmp`, STATE_FILE);
};

const operator = new Client(config.api, { token: config.operatorToken });

/** Plans the workspace list once; later runs keep the same IDs. */
const plan = () => {
  const wanted = [{ key: "large", large: true }];
  for (let index = 0; index < config.workspaces; index += 1) {
    wanted.push({
      key: `small-${String(index).padStart(4, "0")}`,
      large: false,
    });
  }
  for (const { key, large } of wanted) {
    if (state.workspaces.some((workspace) => workspace.key === key)) continue;
    state.workspaces.push({
      key,
      large,
      id: randomUUID(),
      name: `Load test ${key}`,
      login_identifier: `lt-${key}.${config.identifierDomain}`,
      owner_email: `lt-owner-${key}@${config.ownerDomain}`,
      items: large ? config.largeItems : config.smallItems,
      receipts: large ? config.largeReceipts : config.smallReceipts,
      done: {},
    });
  }
  save();
};

const withRetry = async (label, action) => {
  for (let attempt = 1; ; attempt += 1) {
    try {
      return await action();
    } catch (error) {
      const retryable =
        error instanceof HttpError ? RETRYABLE.has(error.status) : true;
      if (!retryable || attempt >= MAX_ATTEMPTS) throw error;
      log(
        `${label}: attempt ${attempt} failed (${error.message.slice(0, 160)}), retrying`,
      );
      await sleep(1_000 * attempt);
    }
  }
};

const createWorkspace = async (workspace) => {
  if (workspace.done.created) return;
  await withRetry(`create ${workspace.key}`, () =>
    operator.call("PUT", `/operator/workspaces/${workspace.id}`, {
      body: {
        name: workspace.name,
        login_identifier: workspace.login_identifier,
        owner_email: workspace.owner_email,
        owner_display_name: `Load test owner ${workspace.key}`,
      },
    }),
  );
  workspace.done.created = true;
};

const onboardingSecrets = async (email) => {
  const deadline = Date.now() + 60_000;
  while (Date.now() < deadline) {
    const query = encodeURIComponent(`to:"${email}"`);
    const found = await fetch(
      `${config.mailpit}/api/v1/search?query=${query}&limit=1`,
    ).then((response) => response.json());
    const message = found.messages?.[0];
    if (message) {
      const full = await fetch(
        `${config.mailpit}/api/v1/message/${message.ID}`,
      ).then((response) => response.text());
      const text = full.replaceAll("\\u0026", "&").replaceAll("&amp;", "&");
      const onboarding = text.match(/onboarding_secret=([A-Za-z0-9_-]+)/)?.[1];
      const invitation = text.match(/invitation_secret=([A-Za-z0-9_-]+)/)?.[1];
      if (onboarding && invitation) return { onboarding, invitation };
      throw new Error(`The email to ${email} has no onboarding link`);
    }
    await sleep(250);
  }
  throw new Error(`No invitation email reached ${email}`);
};

/** Accepts the owner invitation and issues a personal token for the load test. */
const onboard = async (workspace) => {
  if (workspace.token) return;
  const secrets = await onboardingSecrets(workspace.owner_email);
  const session = new Client(config.api);
  await session.call("POST", "/onboarding/complete", {
    body: {
      invitation_secret: secrets.invitation,
      onboarding_secret: secrets.onboarding,
      password: config.password,
    },
  });
  const token = await session.call("POST", "/personal-access-tokens", {
    body: { label: "load test", permissions: TOKEN_PERMISSIONS },
  });
  workspace.token = token.secret ?? token.token;
  if (!workspace.token) throw new Error(`No token secret for ${workspace.key}`);
  save();
};

const client = (workspace) =>
  new Client(config.api, { token: workspace.token });

const publishBlueprints = async (workspace) => {
  if (workspace.done.blueprints) return;
  const api = client(workspace);
  workspace.blueprint_ids = {};
  for (const definition of DEFINITIONS) {
    const created = await api.call("POST", "/blueprints", {
      body: { definition },
    });
    const { id, version, code } = created.blueprint;
    await api.call("POST", `/blueprints/${id}/versions/${version}/publish`);
    workspace.blueprint_ids[code] = id;
  }
  const contexts = await api.call("GET", "/contexts");
  const list = Array.isArray(contexts) ? contexts : contexts.items;
  workspace.context_id = (
    list.find((context) => context.code === "default") ?? list[0]
  ).id;
  workspace.done.blueprints = true;
  save();
};

const batch = (api, operations, label) =>
  withRetry(label, () =>
    api.call("POST", "/v1/records/batch", { body: { operations } }),
  );

const create = (blueprint, values, record_id = randomUUID()) => ({
  op: "create",
  record_id,
  blueprint: { code: blueprint },
  values,
});

const loadCategories = async (workspace) => {
  if (workspace.done.categories) return;
  const api = client(workspace);
  const roots = [];
  const operations = [];
  for (let root = 0; root < CATEGORY_SHAPE.roots; root += 1) {
    const op = create(
      BLUEPRINTS.category,
      categoryValues(`${WORDS[root]} goods`),
    );
    roots.push(op.record_id);
    operations.push(op);
  }
  const leaves = [];
  roots.forEach((parent, root) => {
    for (let child = 0; child < CATEGORY_SHAPE.children; child += 1) {
      const op = create(
        BLUEPRINTS.category,
        categoryValues(
          `${WORDS[root]} ${WORDS[(root + child + 5) % WORDS.length]}`,
          parent,
        ),
      );
      leaves.push(op.record_id);
      operations.push(op);
    }
  });
  await batch(api, operations, `${workspace.key} categories`);
  workspace.categories = { roots, leaves };
  workspace.done.categories = true;
  save();
};

const sampleEvery = (workspace) =>
  Math.max(
    1,
    Math.floor(
      workspace.items / SAMPLE_IDS[workspace.large ? "large" : "small"],
    ),
  );

const loadItems = async (workspace, concurrency, upTo = workspace.items) => {
  const api = client(workspace);
  const random = rng(workspace.id.charCodeAt(0) * 7919 + workspace.items);
  workspace.loaded_items ??= 0;
  workspace.sample_item_ids ??= [];
  const step = sampleEvery(workspace);
  const started = Date.now();
  while (workspace.loaded_items < upTo) {
    // A round of batches in flight, then a checkpoint.
    const round = [];
    for (
      let first = workspace.loaded_items;
      first < upTo && round.length < concurrency;
      first += MAX_BATCH_OPERATIONS
    ) {
      round.push(first);
    }
    const results = await pool(round, concurrency, async (first) => {
      const operations = [];
      const end = Math.min(first + MAX_BATCH_OPERATIONS, upTo);
      for (let index = first; index < end; index += 1) {
        const leaves = workspace.categories.leaves;
        operations.push(
          create(
            BLUEPRINTS.item,
            itemValues(random, index, leaves[index % leaves.length]),
          ),
        );
      }
      await batch(api, operations, `${workspace.key} items ${first}`);
      return operations
        .map((op, offset) =>
          (first + offset) % step === 0 ? op.record_id : null,
        )
        .filter(Boolean);
    });
    workspace.sample_item_ids.push(...results.flat());
    workspace.loaded_items = Math.min(
      upTo,
      round.at(-1) + MAX_BATCH_OPERATIONS,
    );
    save();
    if (workspace.large) {
      const rate = workspace.loaded_items / ((Date.now() - started) / 1000);
      log(
        `${workspace.key}: ${workspace.loaded_items}/${workspace.items} items (${rate.toFixed(0)}/s)`,
      );
    }
  }
};

const loadReceipts = async (
  workspace,
  concurrency,
  upTo = workspace.receipts,
) => {
  const api = client(workspace);
  const random = rng(workspace.id.charCodeAt(1) * 104729 + workspace.receipts);
  workspace.loaded_receipts ??= 0;
  workspace.sample_receipt_ids ??= [];
  const started = Date.now();
  while (workspace.loaded_receipts < upTo) {
    const round = [];
    for (
      let first = workspace.loaded_receipts;
      first < upTo && round.length < concurrency;
      first += RECEIPTS_PER_BATCH
    ) {
      round.push(first);
    }
    const results = await pool(round, concurrency, async (first) => {
      const receipts = [];
      const lines = [];
      const end = Math.min(first + RECEIPTS_PER_BATCH, upTo);
      for (let index = first; index < end; index += 1) {
        const receipt = create(
          BLUEPRINTS.receipt,
          receiptValues(
            `GR-${String(index).padStart(7, "0")}`,
            `Supplier ${index % 97}`,
          ),
        );
        receipts.push(receipt);
        for (let line = 0; line < LINES_PER_RECEIPT; line += 1) {
          // Only items already loaded: a line's movement needs its item.
          const itemIndex = Math.floor(random() * workspace.loaded_items);
          lines.push({
            sku: sku(itemIndex),
            op: create(
              BLUEPRINTS.line,
              lineValues(
                receipt.record_id,
                sku(itemIndex),
                1 + Math.floor(random() * 20),
              ),
            ),
          });
        }
      }
      // Every batch locks the items it moves in SKU order, so concurrent
      // batches cannot deadlock on each other's items.
      lines.sort((a, b) => a.sku.localeCompare(b.sku));
      await batch(
        api,
        [...receipts, ...lines.map((line) => line.op)],
        `${workspace.key} receipts ${first}`,
      );
      return receipts[0].record_id;
    });
    workspace.sample_receipt_ids.push(...results);
    workspace.loaded_receipts = Math.min(
      upTo,
      round.at(-1) + RECEIPTS_PER_BATCH,
    );
    save();
    if (workspace.large) {
      const rate = workspace.loaded_receipts / ((Date.now() - started) / 1000);
      log(
        `${workspace.key}: ${workspace.loaded_receipts}/${workspace.receipts} receipts (${rate.toFixed(0)}/s)`,
      );
    }
  }
};

/** A warning rule and two workflows, so writes queue background tasks. */
const enableAutomation = async (workspace) => {
  if (workspace.done.automation) return;
  const api = client(workspace);
  const rule = await api.call("POST", "/rules", {
    body: {
      blueprint_id: workspace.blueprint_ids[BLUEPRINTS.item],
      context_id: null,
      definition: RULE,
    },
  });
  const ruleId = rule.id ?? rule.rule?.id;
  await api.call("POST", `/rules/${ruleId}/enable`, { body: {} });
  workspace.rule_id = ruleId;
  for (const definition of WORKFLOWS) {
    const workflow = await api.call("POST", "/workflows", {
      body: { definition },
    });
    await api.call("POST", `/workflows/${workflow.id}/versions/1/publish`);
    await api.call("POST", `/workflows/${workflow.id}/versions/1/enable`);
  }
  workspace.done.automation = true;
  save();
};

/** Items loaded between receipt rounds in the large workspace. */
const LARGE_CHUNK_ITEMS = 10_000;

const loadWorkspace = async (workspace, concurrency, budgetSeconds = 0) => {
  const started = Date.now();
  const withinBudget = () =>
    !budgetSeconds || Date.now() - started < budgetSeconds * 1000;
  await publishBlueprints(workspace);
  await loadCategories(workspace);
  // Items and receipts alternate in chunks, so a load stopped early still
  // has lines and movements in proportion; rerunning setup continues it.
  while ((workspace.loaded_items ?? 0) < workspace.items && withinBudget()) {
    const items = Math.min(
      workspace.items,
      (workspace.loaded_items ?? 0) + LARGE_CHUNK_ITEMS,
    );
    await loadItems(workspace, concurrency, items);
    await loadReceipts(
      workspace,
      concurrency,
      Math.floor((workspace.receipts * items) / workspace.items),
    );
  }
  if ((workspace.loaded_items ?? 0) >= workspace.items) {
    await loadReceipts(workspace, concurrency);
  } else {
    log(
      `${workspace.key}: budget spent at ${workspace.loaded_items} items and ${workspace.loaded_receipts} receipts`,
    );
  }
  await enableAutomation(workspace);
  workspace.done.loaded = true;
  save();
};

const timed = async (label, action) => {
  const started = Date.now();
  await action();
  const seconds = (Date.now() - started) / 1000;
  state.setup_seconds = { ...state.setup_seconds, [label]: seconds };
  save();
  log(`${label}: ${seconds.toFixed(1)}s`);
};

plan();
await timed("workspaces", () =>
  pool(state.workspaces, config.concurrency, async (workspace) => {
    await createWorkspace(workspace);
    await onboard(workspace);
  }),
);
const small = state.workspaces.filter((workspace) => !workspace.large);
const large = state.workspaces.filter((workspace) => workspace.large);
// Small workspaces load one batch at a time, several workspaces at once,
// since different workspaces do not share write locks.
await timed("small catalogs", () =>
  pool(small, config.concurrency, (workspace) => loadWorkspace(workspace, 1)),
);
await timed("large catalog", () =>
  pool(large, 1, (workspace) =>
    loadWorkspace(
      workspace,
      config.largeConcurrency,
      config.largeBudgetSeconds,
    ),
  ),
);
log(`setup complete: ${state.workspaces.length} workspaces in ${STATE_FILE}`);
