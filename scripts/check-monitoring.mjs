#!/usr/bin/env node
// Fails when the Grafana dashboard or the alert rules in deploy/monitoring
// name a metric that no Rust source emits, so a renamed series cannot leave
// a panel or an alert silently empty.
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

const root = new URL('..', import.meta.url).pathname;
const monitoringFiles = [
  'deploy/monitoring/grafana-dashboard.json',
  'deploy/monitoring/attricat-alerts.yml',
];
const sourceRoots = ['apps/api/src', 'crates'];
// Series Prometheus derives from one histogram.
const histogramSuffix = /_(bucket|sum|count)$/;
const metricName = /\battricat_[a-z0-9_]+\b/g;

const rustSources = (directory) =>
  readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) return entry.name === 'target' ? [] : rustSources(path);
    return entry.name.endsWith('.rs') ? [path] : [];
  });

const emitted = new Set(
  sourceRoots
    .flatMap((directory) => rustSources(join(root, directory)))
    .flatMap((path) =>
      [...readFileSync(path, 'utf8').matchAll(/"(attricat_[a-z0-9_]+)"/g)].map(
        (match) => match[1],
      ),
    ),
);

// Parsing the dashboard also proves it is valid JSON.
JSON.parse(readFileSync(join(root, monitoringFiles[0]), 'utf8'));

const missing = monitoringFiles.flatMap((file) =>
  [...new Set(readFileSync(join(root, file), 'utf8').match(metricName) ?? [])]
    .filter(
      (name) => !emitted.has(name) && !emitted.has(name.replace(histogramSuffix, '')),
    )
    .map((name) => `${file}: ${name}`),
);

if (missing.length > 0) {
  console.error(`Metrics that no source emits:\n${missing.join('\n')}`);
  process.exit(1);
}
console.log('Every monitored metric is emitted.');
