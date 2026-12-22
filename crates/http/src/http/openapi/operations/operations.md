# Health and operations

Data health, the running version, and failed event deliveries. The health probes (`/health`, `/health/live`, `/health/ready`) and `/metrics` answer outside this API; see the [API reference](/reference/api/#base-url).

## GET /system/health

Read the running version

The running API version, source branch, and commit. Needs `data_health.read`.

## GET /data-health/summary

Read the data-health summary

Takes `stale_after_days`. Needs `data_health.read`.

## GET /data-health/blueprints

Read data health per blueprint

Takes `stale_after_days`. Needs `data_health.read`.

## GET /data-health/freshness

Read value freshness

Needs `data_health.read`.

## GET /data-health/completeness

Read completeness

Needs `data_health.read`.

## GET /data-health/contexts

Read data health per context

Needs `data_health.read`.

## GET /data-health/relationships

Read relationship health

Needs `data_health.read`.

## GET /data-health/storage

Read storage use

Needs `data_health.read`.

## GET /data-health/background-processing

Read background processing status

Queue counts and lag of the workspace's background work. Needs `data_health.read`.

## POST /data-health/refresh

Clear the data-health cache

## GET /event-deliveries/dead-letters

List failed event deliveries

Needs `roles.manage`.

## POST /event-deliveries/{consumer_id}/{event_id}/replay

Replay a failed event delivery

Needs `roles.manage`.
