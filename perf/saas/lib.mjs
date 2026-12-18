// Shared helpers of the multi-workspace load test: configuration, HTTP with
// latency samples, and percentile summaries. No dependencies beyond Node.

import { readFileSync, existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

export const here = dirname(fileURLToPath(import.meta.url));
export const STATE_FILE =
  process.env.LOADTEST_STATE || join(here, ".state", "state.json");

/** Reads a required setting, or one with a default. */
export const setting = (name, fallback) => {
  const value = process.env[name];
  if (value !== undefined && value !== "") return value;
  if (fallback !== undefined) return fallback;
  throw new Error(`${name} is required (see docs/performance-validation.md)`);
};

export const intSetting = (name, fallback) => {
  const value = Number.parseInt(setting(name, String(fallback)), 10);
  if (!Number.isFinite(value) || value < 0) {
    throw new Error(`${name} must be a non-negative integer`);
  }
  return value;
};

/** The API base URL, including the `/api` prefix when the target serves the SPA too. */
export const apiUrl = () => setting("ATTRICAT_API_URL").replace(/\/$/, "");

export const loadState = () => {
  if (!existsSync(STATE_FILE)) {
    throw new Error(`No ${STATE_FILE}; run the setup step first`);
  }
  return JSON.parse(readFileSync(STATE_FILE, "utf8"));
};

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Latency samples per named path, with error counts by status. */
export class Recorder {
  constructor() {
    this.paths = new Map();
  }

  entry(path) {
    let entry = this.paths.get(path);
    if (!entry) {
      entry = { samples: [], errors: 0, statuses: {} };
      this.paths.set(path, entry);
    }
    return entry;
  }

  record(path, ms, status, ok) {
    const entry = this.entry(path);
    entry.samples.push(ms);
    if (!ok) {
      entry.errors += 1;
      entry.statuses[status] = (entry.statuses[status] || 0) + 1;
    }
  }

  summary() {
    const rows = {};
    for (const [path, entry] of [...this.paths].sort()) {
      rows[path] = summarize(entry.samples, entry.errors, entry.statuses);
    }
    return rows;
  }
}

export const percentile = (sorted, p) => {
  if (sorted.length === 0) return null;
  const index = Math.min(
    sorted.length - 1,
    Math.ceil((p / 100) * sorted.length) - 1,
  );
  return sorted[Math.max(0, index)];
};

export const summarize = (samples, errors = 0, statuses = {}) => {
  const sorted = [...samples].sort((a, b) => a - b);
  const round = (value) =>
    value === null ? null : Math.round(value * 10) / 10;
  return {
    count: sorted.length,
    errors,
    error_rate: sorted.length ? errors / sorted.length : 0,
    statuses,
    p50: round(percentile(sorted, 50)),
    p95: round(percentile(sorted, 95)),
    p99: round(percentile(sorted, 99)),
    max: round(sorted.at(-1) ?? null),
  };
};

export class HttpError extends Error {
  constructor(method, path, status, body) {
    super(`${method} ${path} -> ${status}: ${body.slice(0, 500)}`);
    this.status = status;
    this.body = body;
  }
}

/**
 * One API client: a bearer token or a cookie session. `call` returns the
 * parsed body and throws on a failure status; `timed` records the latency
 * under a path name and never throws for HTTP failures.
 */
export class Client {
  constructor(base, { token, recorder } = {}) {
    this.base = base;
    this.token = token;
    this.recorder = recorder;
    this.cookies = new Map();
  }

  headers(extra = {}, json = true) {
    const headers = { ...extra };
    if (json) headers["content-type"] = "application/json";
    if (this.token) headers.authorization = `Bearer ${this.token}`;
    if (this.cookies.size) {
      headers.cookie = [...this.cookies]
        .map(([k, v]) => `${k}=${v}`)
        .join("; ");
      const csrf = this.cookies.get("attricat_csrf");
      if (csrf) headers["x-attricat-csrf"] = csrf;
    }
    return headers;
  }

  keepCookies(response) {
    for (const line of response.headers.getSetCookie?.() || []) {
      const [pair] = line.split(";");
      const at = pair.indexOf("=");
      this.cookies.set(pair.slice(0, at).trim(), pair.slice(at + 1).trim());
    }
  }

  async raw(method, path, { body, form, headers } = {}) {
    const init = { method, headers: this.headers(headers, form === undefined) };
    if (form !== undefined) init.body = form;
    else if (body !== undefined) init.body = JSON.stringify(body);
    const response = await fetch(`${this.base}${path}`, init);
    this.keepCookies(response);
    return response;
  }

  async call(method, path, options) {
    const response = await this.raw(method, path, options);
    const text = await response.text();
    if (!response.ok) throw new HttpError(method, path, response.status, text);
    return text ? JSON.parse(text) : null;
  }

  /** Calls and records `name`; returns `{ ok, status, body }`. */
  async timed(name, method, path, options) {
    const started = performance.now();
    let status = 0;
    let text = "";
    try {
      const response = await this.raw(method, path, options);
      status = response.status;
      text = await response.text();
    } catch (error) {
      text = String(error);
    }
    const ms = performance.now() - started;
    const ok = status >= 200 && status < 300;
    this.recorder?.record(name, ms, status, ok);
    let body = null;
    if (ok && text) {
      try {
        body = JSON.parse(text);
      } catch {
        body = null;
      }
    }
    return { ok, status, body, text, ms };
  }
}

/** Runs `worker(item)` over `items` with at most `limit` in flight. */
export const pool = async (items, limit, worker) => {
  const results = new Array(items.length);
  let next = 0;
  const run = async () => {
    while (next < items.length) {
      const index = next++;
      results[index] = await worker(items[index], index);
    }
  };
  await Promise.all(Array.from({ length: Math.min(limit, items.length) }, run));
  return results;
};

/** A deterministic pseudo-random generator, so reruns build the same catalog. */
export const rng = (seed) => {
  let state = seed >>> 0 || 1;
  return () => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return (state >>> 0) / 0x100000000;
  };
};

export const readSecretFile = (path) =>
  existsSync(path) ? readFileSync(path, "utf8").trim() : undefined;
