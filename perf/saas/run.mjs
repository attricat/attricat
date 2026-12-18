// Drives concurrent users across the load-test workspaces and reports
// p50/p95/p99 latency and error rate per path, background-task latency,
// database size, and whether the large workspace slows the small ones.
//
// Two phases run back to back:
//   baseline  only small-workspace users; the large workspace is idle.
//   mixed     the same small-workspace users plus users of the large
//             workspace, which also gets a background backlog (a manual rule
//             run and a bulk price change that queues workflow runs).
// Comparing the small workspaces' numbers between the phases answers whether
// a large neighbour slows them.

import { execFileSync } from "node:child_process";
import { cpus, loadavg, totalmem } from "node:os";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { randomInt, randomUUID } from "node:crypto";
import {
  Client,
  Recorder,
  STATE_FILE,
  apiUrl,
  intSetting,
  loadState,
  pool,
  rng,
  setting,
  sleep,
  summarize,
} from "./lib.mjs";
import {
  BLUEPRINTS,
  LINES_PER_RECEIPT,
  WORDS,
  itemValues,
  lineValues,
  receiptValues,
  scalarValue,
  sku,
  tinyPng,
} from "./catalog.mjs";

const config = {
  api: apiUrl(),
  users: intSetting("LOADTEST_USERS", 48),
  largeUsers: intSetting("LOADTEST_LARGE_USERS", 16),
  phaseSeconds: intSetting("LOADTEST_PHASE_SECONDS", 120),
  thinkMs: intSetting("LOADTEST_THINK_MS", 100),
  backlogUpdates: intSetting("LOADTEST_BACKLOG_UPDATES", 5_000),
  probeTimeoutMs: intSetting("LOADTEST_PROBE_TIMEOUT_MS", 120_000),
  probesPerTier: intSetting("LOADTEST_PROBES_PER_TIER", 4),
  databaseUrl: process.env.LOADTEST_DATABASE_URL || "",
  phases: setting("LOADTEST_PHASES", "baseline,mixed").split(","),
};

/** Relative weights of what a user does next. */
const ACTIONS = [
  ["search_text", 16],
  ["search_relationship_sort", 6],
  ["search_keyset", 6],
  ["search_filters_total", 6],
  ["facet_children", 6],
  ["record_read", 14],
  ["receipt_read_owned", 5],
  ["list_category_items", 6],
  ["list_movements", 4],
  ["record_create", 6],
  ["record_update", 6],
  ["receipt_create", 3],
  ["file_upload", 3],
];
const TOTAL_WEIGHT = ACTIONS.reduce((sum, [, weight]) => sum + weight, 0);
const PAGE = { size: 25, cursor: null };
const PROBE_POLL_MS = 500;
const NEW_ITEM_TAG = "lt-new";

const state = loadState();
const small = state.workspaces.filter(
  (workspace) => !workspace.large && workspace.done.loaded,
);
const large = state.workspaces.find(
  (workspace) => workspace.large && workspace.done.loaded,
);
if (small.length === 0)
  throw new Error("No loaded small workspaces; run setup first");

const log = (...args) =>
  console.log(new Date().toISOString().slice(11, 19), ...args);

const pick = (random, list) => list[Math.floor(random() * list.length)];

const chooseAction = (random) => {
  let roll = random() * TOTAL_WEIGHT;
  for (const [name, weight] of ACTIONS) {
    roll -= weight;
    if (roll < 0) return name;
  }
  return ACTIONS[0][0];
};

/** Background-task latency probes: time from an item create to its workflow tag. */
class Probes {
  constructor() {
    this.samples = { small: [], large: [] };
    this.timeouts = { small: 0, large: 0 };
    this.pending = new Set();
    this.active = { small: 0, large: 0 };
  }

  /**
   * Follows a sample of creates: at most `probesPerTier` at a time, so slow
   * workflows do not turn the probes themselves into the load.
   */
  watch(tier, workspace, recordId) {
    if (this.active[tier] >= config.probesPerTier) return;
    this.active[tier] += 1;
    const client = new Client(config.api, { token: workspace.token });
    const started = performance.now();
    const probe = (async () => {
      while (performance.now() - started < config.probeTimeoutMs) {
        await sleep(PROBE_POLL_MS);
        const response = await client.timed(
          "probe",
          "GET",
          `/v1/records/${recordId}`,
        );
        if (response.body?.record?.system_tags?.includes(NEW_ITEM_TAG)) {
          this.samples[tier].push(performance.now() - started);
          return;
        }
      }
      this.timeouts[tier] += 1;
    })();
    this.pending.add(probe);
    probe.finally(() => {
      this.active[tier] -= 1;
      this.pending.delete(probe);
    });
  }

  async settle() {
    await Promise.all([...this.pending]);
  }

  summary() {
    return Object.fromEntries(
      Object.entries(this.samples).map(([tier, samples]) => [
        tier,
        { ...summarize(samples), timeouts: this.timeouts[tier] },
      ]),
    );
  }
}

/** One user's request mix against one workspace. */
const act = async (name, workspace, client, random, probes, tier) => {
  const blueprint = { code: BLUEPRINTS.item };
  const search = (path, body) =>
    client.timed(path, "POST", "/v1/records/search", { body });
  const item = () => pick(random, workspace.sample_item_ids);
  switch (name) {
    case "search_text":
      return search(name, {
        blueprint,
        query: pick(random, WORDS),
        sort: { field: "price", direction: "asc" },
        page: PAGE,
      });
    case "search_relationship_sort":
      return search(name, {
        blueprint,
        sort: { field: "category.name", direction: "asc" },
        page: PAGE,
      });
    case "search_keyset": {
      const first = await search(name, {
        blueprint,
        sort: { field: "sku", direction: "asc" },
        page: PAGE,
      });
      const cursor = first.body?.next_cursor;
      if (!cursor) return first;
      return search(name, {
        blueprint,
        sort: { field: "sku", direction: "asc" },
        page: { size: PAGE.size, cursor },
      });
    }
    case "search_filters_total":
      return search(name, {
        blueprint,
        filters: [
          {
            field: "price",
            operator: "gte",
            value: Math.floor(random() * 500),
          },
          { field: "brand", operator: "eq", value: "Contoso" },
        ],
        include_total: true,
        page: PAGE,
      });
    case "facet_children":
      return client.timed(
        name,
        "POST",
        "/v1/records/facets/relationship-tree/children",
        {
          body: {
            blueprint,
            source_relationship_field: "category",
            hierarchy_field: "parent",
            context_id: workspace.context_id,
            parent_id:
              random() < 0.5 ? null : pick(random, workspace.categories.roots),
          },
        },
      );
    case "record_read":
      return client.timed(name, "GET", `/v1/records/${item()}`);
    case "receipt_read_owned":
      return client.timed(
        name,
        "GET",
        `/v1/records/${pick(random, workspace.sample_receipt_ids)}?include=owned_records`,
      );
    case "list_category_items": {
      const category = pick(random, workspace.categories.leaves);
      return client.timed(
        name,
        "GET",
        `/records?blueprint=${BLUEPRINTS.item}&related_from=${category}&relationship=category&limit=25`,
      );
    }
    case "list_movements":
      return client.timed(name, "GET", `/v1/records/${item()}/movements`);
    case "record_create": {
      // Not from `random`: every run and phase needs SKUs nobody used before.
      const index = 10_000_000 + randomInt(89_999_999);
      const response = await client.timed(name, "POST", "/v1/records", {
        body: {
          blueprint,
          values: itemValues(
            random,
            index,
            pick(random, workspace.categories.leaves),
          ),
        },
      });
      const id = response.body?.record?.id ?? response.body?.id;
      if (response.ok && probes && id) probes.watch(tier, workspace, id);
      return response;
    }
    case "record_update": {
      const id = item();
      return client.timed(name, "PUT", `/v1/records/${id}`, {
        body: {
          values: [scalarValue("price", Math.round(random() * 100_000) / 100)],
        },
      });
    }
    case "receipt_create": {
      const receiptId = randomUUID();
      const lines = [];
      for (let line = 0; line < LINES_PER_RECEIPT; line += 1) {
        lines.push(sku(Math.floor(random() * workspace.loaded_items)));
      }
      lines.sort();
      return client.timed(name, "POST", "/v1/records/batch", {
        body: {
          operations: [
            {
              op: "create",
              record_id: receiptId,
              blueprint: { code: BLUEPRINTS.receipt },
              values: receiptValues(
                `LT-${receiptId.slice(0, 8)}`,
                "Load test supplier",
              ),
            },
            ...lines.map((itemSku) => ({
              op: "create",
              blueprint: { code: BLUEPRINTS.line },
              values: lineValues(
                receiptId,
                itemSku,
                1 + Math.floor(random() * 5),
              ),
            })),
          ],
        },
      });
    }
    case "file_upload": {
      const form = new FormData();
      form.append(
        "file",
        new Blob([tinyPng(Math.floor(random() * 256))], { type: "image/png" }),
        "item.png",
      );
      return client.timed(
        name,
        "POST",
        `/records/${item()}/file-attributes/image/uploads`,
        {
          form,
        },
      );
    }
    default:
      throw new Error(`unknown action ${name}`);
  }
};

/**
 * Runs users until `deadline`. A small-workspace user moves to another
 * small workspace for every iteration, so all of them see traffic.
 */
const runUsers = async ({
  count,
  tier,
  workspaces,
  recorder,
  probes,
  deadline,
  seed,
}) => {
  // Records each path twice: under its tier for the report, and alone for
  // the tier's overall numbers.
  const tiered = new Recorder();
  const both = {
    record: (path, ms, status, ok) => {
      recorder.record(`${tier} ${path}`, ms, status, ok);
      tiered.record(path, ms, status, ok);
    },
  };
  const clients = new Map(
    workspaces.map((workspace) => [
      workspace.id,
      new Client(config.api, { token: workspace.token, recorder: both }),
    ]),
  );
  const user = async (index) => {
    const random = rng(seed + index * 7_919);
    while (Date.now() < deadline) {
      const workspace = pick(random, workspaces);
      await act(
        chooseAction(random),
        workspace,
        clients.get(workspace.id),
        random,
        probes,
        tier,
      );
      if (config.thinkMs) await sleep(config.thinkMs * (0.5 + random()));
    }
  };
  await Promise.all(Array.from({ length: count }, (_, index) => user(index)));
  return tiered;
};

/** A backlog in the large workspace: a manual rule run and a bulk price change. */
const largeBacklog = async () => {
  if (!large) return null;
  const client = new Client(config.api, { token: large.token });
  const started = Date.now();
  const run = await client.call("POST", `/rules/${large.rule_id}/run-now`, {
    body: { dry_run: false, idempotency_key: `load-test-${randomUUID()}` },
  });
  const ids = large.sample_item_ids.slice(0, config.backlogUpdates);
  const random = rng(42);
  let failed = 0;
  // A batch updates 50 items; each update queues a workflow run and a rule re-check.
  const batches = [];
  for (let first = 0; first < ids.length; first += 50)
    batches.push(ids.slice(first, first + 50));
  await pool(batches, 4, async (batch) => {
    const response = await client.timed(
      "backlog",
      "POST",
      "/v1/records/batch",
      {
        body: {
          operations: batch.map((record_id) => ({
            op: "update",
            record_id,
            values: [
              scalarValue("price", Math.round(random() * 100_000) / 100),
            ],
          })),
        },
      },
    );
    if (!response.ok) failed += 1;
  });
  return {
    rule_run_id: run.id,
    updated_items: ids.length,
    failed_batches: failed,
    enqueue_seconds: (Date.now() - started) / 1000,
  };
};

const psql = (sql) =>
  execFileSync("psql", [config.databaseUrl, "-AtF", "\t", "-c", sql], {
    encoding: "utf8",
  })
    .trim()
    .split("\n")
    .filter(Boolean)
    .map((line) => line.split("\t"));

/** Database size, the largest tables, and the task queue by workspace tier. */
const databaseReport = () => {
  if (!config.databaseUrl) return null;
  const [[size]] = psql(
    "SELECT pg_size_pretty(pg_database_size(current_database()))",
  );
  const tables = psql(
    "SELECT relname, pg_size_pretty(pg_total_relation_size(c.oid)), c.reltuples::bigint FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE c.relkind = 'r' AND n.nspname = 'public' ORDER BY pg_total_relation_size(c.oid) DESC LIMIT 12",
  ).map(([table, total, rows]) => ({ table, total, rows: Number(rows) }));
  const largeId = large?.id ?? "00000000-0000-0000-0000-000000000000";
  const tasks = psql(
    `SELECT CASE WHEN workspace_id = '${largeId}' THEN 'large' ELSE 'small' END, status, count(*) FROM tasks GROUP BY 1, 2 ORDER BY 1, 2`,
  ).map(([tier, status, count]) => ({ tier, status, count: Number(count) }));
  return { size, tables, tasks };
};

const queueDepth = () => {
  if (!config.databaseUrl) return null;
  return Number(
    psql(
      "SELECT count(*) FROM tasks WHERE status IN ('queued', 'leased')",
    )[0][0],
  );
};

const runPhase = async (phase) => {
  const recorder = new Recorder();
  const probes = new Probes();
  const deadline = Date.now() + config.phaseSeconds * 1000;
  log(
    `${phase}: ${config.users} small-workspace users for ${config.phaseSeconds}s`,
  );
  const users = [
    runUsers({
      count: config.users,
      tier: "small",
      workspaces: small,
      recorder,
      probes,
      deadline,
      seed: 1,
    }),
  ];
  let backlog = null;
  if (phase === "mixed" && large) {
    log(
      `${phase}: plus ${config.largeUsers} large-workspace users and a backlog`,
    );
    backlog = largeBacklog();
    users.push(
      runUsers({
        count: config.largeUsers,
        tier: "large",
        workspaces: [large],
        recorder,
        probes,
        deadline,
        seed: 2,
      }),
    );
  }
  const depthSamples = [];
  const sampler = (async () => {
    while (Date.now() < deadline) {
      const depth = queueDepth();
      if (depth !== null) depthSamples.push(depth);
      await sleep(5_000);
    }
  })();
  const tiers = await Promise.all(users);
  const backlogResult = await backlog;
  await sampler;
  await probes.settle();
  const requests = [...recorder.paths.values()].reduce(
    (sum, entry) => sum + entry.samples.length,
    0,
  );
  return {
    phase,
    seconds: config.phaseSeconds,
    throughput_rps: Math.round((requests / config.phaseSeconds) * 10) / 10,
    paths: recorder.summary(),
    small_overall: tiers[0] ? overall(tiers[0]) : null,
    large_overall: tiers[1] ? overall(tiers[1]) : null,
    task_latency_ms: probes.summary(),
    queue_depth: depthSamples.length
      ? { max: Math.max(...depthSamples), last: depthSamples.at(-1) }
      : null,
    backlog: backlogResult,
  };
};

const overall = (recorder) => {
  const samples = [];
  let errors = 0;
  for (const entry of recorder.paths.values()) {
    samples.push(...entry.samples);
    errors += entry.errors;
  }
  return summarize(samples, errors);
};

const markdown = (report) => {
  const lines = [];
  for (const phase of report.phases) {
    lines.push(`### ${phase.phase} (${phase.throughput_rps} req/s)`, "");
    lines.push(
      "| Path | Requests | Errors | p50 ms | p95 ms | p99 ms |",
      "| --- | ---: | ---: | ---: | ---: | ---: |",
    );
    for (const [path, row] of Object.entries(phase.paths)) {
      const errors = row.errors
        ? `${row.errors} (${JSON.stringify(row.statuses)})`
        : "0";
      lines.push(
        `| ${path} | ${row.count} | ${errors} | ${row.p50} | ${row.p95} | ${row.p99} |`,
      );
    }
    for (const [tier, row] of Object.entries(phase.task_latency_ms)) {
      if (row.count || row.timeouts) {
        lines.push(
          `| ${tier} workflow tag after create | ${row.count} | ${row.timeouts} timed out | ${row.p50} | ${row.p95} | ${row.p99} |`,
        );
      }
    }
    lines.push("");
  }
  return lines.join("\n");
};

const report = {
  started_at: new Date().toISOString(),
  config: { ...config, databaseUrl: config.databaseUrl ? "(set)" : "" },
  workspaces: {
    small: small.length,
    small_items_each: small[0].loaded_items,
    small_receipts_each: small[0].loaded_receipts,
    large_items: large?.loaded_items ?? 0,
    large_receipts: large?.loaded_receipts ?? 0,
  },
  setup_seconds: state.setup_seconds,
  // The driver shares the host with the server in a local run; a busy host
  // inflates every number, so record how busy it was.
  host: {
    cpus: cpus().length,
    memory_gb: Math.round(totalmem() / 2 ** 30),
    load_average_at_start: loadavg(),
  },
  phases: [],
};
for (const phase of config.phases) {
  report.phases.push(await runPhase(phase));
  log(`${phase} done`);
}
report.database = databaseReport();
report.host.load_average_at_end = loadavg();
const baseline = report.phases.find((phase) => phase.phase === "baseline");
const mixed = report.phases.find((phase) => phase.phase === "mixed");
if (baseline?.small_overall && mixed?.small_overall) {
  report.large_neighbour_effect = {
    small_p50_ratio: mixed.small_overall.p50 / baseline.small_overall.p50,
    small_p95_ratio: mixed.small_overall.p95 / baseline.small_overall.p95,
    small_task_p95_ms: {
      baseline: baseline.task_latency_ms.small.p95,
      mixed: mixed.task_latency_ms.small.p95,
    },
  };
}
const file = join(
  dirname(STATE_FILE),
  `report-${report.started_at.replace(/[:.]/g, "-")}.json`,
);
mkdirSync(dirname(file), { recursive: true });
writeFileSync(file, JSON.stringify(report, null, 2));
console.log(markdown(report));
console.log(
  JSON.stringify(
    {
      database: report.database,
      large_neighbour_effect: report.large_neighbour_effect,
    },
    null,
    2,
  ),
);
log(`report written to ${file}`);
