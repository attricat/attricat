use crate::persistence_rows::{Db, IntoDomain};
use async_trait::async_trait;
use sqlx::AssertSqlSafe;
use std::{collections::HashSet, time::Duration};

const EVENT_DELIVERY_MATERIALIZATION_BATCH_SIZE: i64 = 100;
/// How long background loops share one read of the active workspace ids.
const POLLED_WORKSPACE_IDS_TTL: Duration = Duration::from_secs(5);

use chrono::{DateTime, Utc};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::{
    domain_events::{DomainEvent, NewDomainEvent},
    task_queue::TaskKind,
};

use super::{AttricatRepository, RepositoryError};
use attricat_cache::{CacheKey, Policy};
use std::sync::Arc;

#[derive(Debug, sqlx::FromRow)]
pub struct EventConsumer {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub watermark: i64,
}

#[derive(Debug, sqlx::FromRow)]
pub struct EventDelivery {
    pub consumer_id: Uuid,
    pub event_id: Uuid,
    pub attempts: i32,
    lease_owner: String,
    pub event: DomainEvent,
}

/// A delivery loaded through its token-fenced shared task.
#[derive(Debug)]
pub struct TaskEventDelivery {
    pub delivery_id: Uuid,
    pub event: DomainEvent,
}

#[derive(sqlx::FromRow)]
struct EventDeliveryRow {
    consumer_id: Uuid,
    event_id: Uuid,
    attempts: i32,
    #[sqlx(flatten)]
    event: Db<DomainEvent>,
}

#[derive(sqlx::FromRow)]
struct EventTaskSeed {
    event_id: Uuid,
    workspace_id: Uuid,
    correlation_id: Uuid,
    causation_id: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
struct TaskEventDeliveryRow {
    delivery_id: Uuid,
    #[sqlx(flatten)]
    event: Db<DomainEvent>,
}

impl From<TaskEventDeliveryRow> for TaskEventDelivery {
    fn from(row: TaskEventDeliveryRow) -> Self {
        Self {
            delivery_id: row.delivery_id,
            event: row.event.into_domain(),
        }
    }
}

impl From<EventDeliveryRow> for EventDelivery {
    fn from(row: EventDeliveryRow) -> Self {
        Self {
            consumer_id: row.consumer_id,
            event_id: row.event_id,
            attempts: row.attempts,
            lease_owner: String::new(),
            event: row.event.into_domain(),
        }
    }
}

pub(crate) async fn lock_outbox_boundary(
    transaction: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
) -> Result<(), RepositoryError> {
    // A registration watermark must not pass an event with an allocated but
    // uncommitted sequence. Workflow activation uses this same boundary.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("workflow-activation-boundary:{workspace_id}"))
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

/// Transport-neutral producer boundary. Implementations must append the event
/// to the caller-owned transaction rather than publish it directly, preserving
/// outbox atomicity.
#[async_trait]
pub trait EventPublisher {
    async fn enqueue_event(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        event: NewDomainEvent,
    ) -> Result<DomainEvent, RepositoryError>;
}

#[async_trait]
impl EventPublisher for AttricatRepository {
    async fn enqueue_event(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        mut event: NewDomainEvent,
    ) -> Result<DomainEvent, RepositoryError> {
        // Events a batch staged come first, as they would have been written.
        if let Some(memo) = self.batch_memo_on(transaction) {
            let staged = memo.take_domain_events();
            self.insert_domain_events(transaction, staged).await?;
        }
        super::add_initiating_actor_metadata(&mut event.metadata, self.audit_context.as_ref());
        event
            .validate()
            .map_err(RepositoryError::InvalidDomainEvent)?;
        // Coordinate every application outbox append with workflow activation's
        // high-water capture. This is a transaction-scoped lock, so an activation
        // boundary cannot overtake an event that has allocated a sequence but has
        // not committed yet.
        let workspace_id = self.workspace_id.0;
        lock_outbox_boundary(transaction, workspace_id).await?;
        Ok(sqlx::query_as::<_, Db<DomainEvent>>(
            r#"INSERT INTO domain_events (
                    id, workspace_id, event_type, aggregate_kind, aggregate_id,
                    correlation_id, causation_id, source_kind, source_name, metadata, payload
                ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
                RETURNING id, sequence, workspace_id, occurred_at, event_type, aggregate_kind,
                    aggregate_id, correlation_id, causation_id, source_kind, source_name, metadata, payload"#,
        )
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .bind(event.event_type)
        .bind(event.aggregate_kind)
        .bind(event.aggregate_id)
        .bind(event.correlation_id)
        .bind(event.causation_id)
        .bind(event.source.kind.as_str())
        .bind(event.source.name)
        .bind(event.metadata)
        .bind(event.payload)
        .fetch_one(&mut **transaction)
        .await?
        .into_domain())
    }
}

impl AttricatRepository {
    /// [`EventPublisher::enqueue_event`] for several events: one outbox
    /// boundary lock and one INSERT. Sequences are allocated in `events`
    /// order.
    pub(crate) async fn enqueue_events(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        events: Vec<NewDomainEvent>,
    ) -> Result<(), RepositoryError> {
        if events.is_empty() {
            return Ok(());
        }
        // Events a batch staged come first, as they would have been written.
        let events = match self.batch_memo_on(transaction) {
            Some(memo) => {
                let mut staged = memo.take_domain_events();
                staged.extend(events);
                staged
            }
            None => events,
        };
        self.insert_domain_events(transaction, events).await
    }

    /// Appends `events` in order with one outbox boundary lock and one
    /// INSERT.
    pub(super) async fn insert_domain_events(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        events: Vec<NewDomainEvent>,
    ) -> Result<(), RepositoryError> {
        if events.is_empty() {
            return Ok(());
        }
        let count = events.len();
        let mut ids = Vec::with_capacity(count);
        let mut event_types = Vec::with_capacity(count);
        let mut aggregate_kinds = Vec::with_capacity(count);
        let mut aggregate_ids = Vec::with_capacity(count);
        let mut correlation_ids = Vec::with_capacity(count);
        let mut causation_ids = Vec::with_capacity(count);
        let mut source_kinds = Vec::with_capacity(count);
        let mut source_names = Vec::with_capacity(count);
        let mut metadata = Vec::with_capacity(count);
        let mut payloads = Vec::with_capacity(count);
        for mut event in events {
            super::add_initiating_actor_metadata(&mut event.metadata, self.audit_context.as_ref());
            event
                .validate()
                .map_err(RepositoryError::InvalidDomainEvent)?;
            ids.push(Uuid::new_v4());
            event_types.push(event.event_type);
            aggregate_kinds.push(event.aggregate_kind);
            aggregate_ids.push(event.aggregate_id);
            correlation_ids.push(event.correlation_id);
            causation_ids.push(event.causation_id);
            source_kinds.push(event.source.kind.as_str().to_owned());
            source_names.push(event.source.name);
            metadata.push(event.metadata);
            payloads.push(event.payload);
        }
        let workspace_id = self.workspace_id.0;
        lock_outbox_boundary(transaction, workspace_id).await?;
        sqlx::query(
            r#"INSERT INTO domain_events (
                    id, workspace_id, event_type, aggregate_kind, aggregate_id,
                    correlation_id, causation_id, source_kind, source_name, metadata, payload
                )
                SELECT e.id, $1, e.event_type, e.aggregate_kind, e.aggregate_id,
                    e.correlation_id, e.causation_id, e.source_kind, e.source_name, e.metadata, e.payload
                FROM unnest($2::uuid[], $3::text[], $4::text[], $5::uuid[], $6::uuid[], $7::uuid[],
                    $8::text[], $9::text[], $10::jsonb[], $11::jsonb[])
                    WITH ORDINALITY AS e(id, event_type, aggregate_kind, aggregate_id, correlation_id,
                        causation_id, source_kind, source_name, metadata, payload, position)
                ORDER BY e.position"#,
        )
        .bind(workspace_id)
        .bind(ids)
        .bind(event_types)
        .bind(aggregate_kinds)
        .bind(aggregate_ids)
        .bind(correlation_ids)
        .bind(causation_ids)
        .bind(source_kinds)
        .bind(source_names)
        .bind(metadata)
        .bind(payloads)
        .execute(&mut **transaction)
        .await?;
        Ok(())
    }

    /// Idempotently registers a consumer. The INSERT's watermark is evaluated
    /// at registration time; replicas racing to register retain the same
    /// durable consumer rather than replaying historical events.
    pub async fn ensure_event_consumer(
        &self,
        name: &str,
    ) -> Result<EventConsumer, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        // Polling existing consumers should not acquire the boundary lock or
        // update their row on every dispatcher iteration.
        if let Some(consumer) = sqlx::query_as::<_, EventConsumer>(
            "SELECT id, workspace_id, name, watermark FROM event_consumers WHERE workspace_id=$1 AND name=$2",
        )
        .bind(workspace_id)
        .bind(name)
        .fetch_optional(&self.pool)
        .await?
        {
            return Ok(consumer);
        }
        let mut transaction = self.pool.begin().await?;
        lock_outbox_boundary(&mut transaction, workspace_id).await?;
        let consumer = sqlx::query_as::<_, EventConsumer>(
            "INSERT INTO event_consumers (id, workspace_id, name, watermark) SELECT $1, $2, $3, COALESCE(max(sequence), 0) FROM domain_events WHERE workspace_id = $2 ON CONFLICT (workspace_id, name) DO UPDATE SET name = EXCLUDED.name RETURNING id, workspace_id, name, watermark",
        )
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .bind(name)
        .fetch_one(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(consumer)
    }

    /// The highest event sequence below which every event has committed.
    /// Read under the outbox boundary, so no event with an allocated but
    /// uncommitted sequence can later appear below it. Event writers hold
    /// the boundary only while they commit, so the wait is normally short;
    /// behind a write that holds it longer than `wait` (a Postgres interval
    /// such as `2s`) this is `None`, so no reader stalls or holds a pooled
    /// connection for long.
    pub(crate) async fn committed_event_high_water(
        &self,
        wait: &str,
    ) -> Result<Option<i64>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let mut transaction = self.pool.begin().await?;
        sqlx::query(AssertSqlSafe(format!("SET LOCAL lock_timeout = '{wait}'")))
            .execute(&mut *transaction)
            .await?;
        match lock_outbox_boundary(&mut transaction, workspace_id).await {
            Ok(()) => {}
            Err(RepositoryError::Database(sqlx::Error::Database(error)))
                if error.code().as_deref() == Some("55P03") =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error),
        }
        let high_water = sqlx::query_scalar::<_, i64>(
            "SELECT COALESCE(max(sequence), 0) FROM domain_events WHERE workspace_id = $1",
        )
        .bind(workspace_id)
        .fetch_one(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(Some(high_water))
    }

    /// Materializes each newly eligible delivery with its task before moving
    /// the consumer watermark. A subscriber gets events from when it subscribes,
    /// not the history before it. The coordinator is deliberately only a
    /// producer; shared-task handlers own execution and all receipt transitions.
    pub async fn materialize_event_delivery_tasks<T: AsRef<str>>(
        &self,
        consumer_name: &str,
        event_types: &[T],
    ) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let event_types: Vec<String> = event_types
            .iter()
            .map(|value| value.as_ref().to_owned())
            .collect();
        // With nothing to deliver the watermark still moves, or retention could
        // never pass it and a later subscriber would be handed the backlog.
        if event_types.is_empty() {
            sqlx::query("UPDATE event_consumers c SET watermark = latest.sequence, updated_at = clock_timestamp() FROM (SELECT max(sequence) AS sequence FROM domain_events WHERE workspace_id = $1) latest WHERE c.workspace_id = $1 AND c.name = $2 AND c.watermark < latest.sequence")
                .bind(workspace_id)
                .bind(consumer_name)
                .execute(&self.pool)
                .await?;
            return Ok(());
        }
        let arrived: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM event_consumers c JOIN domain_events e ON e.workspace_id = c.workspace_id AND e.sequence > c.watermark WHERE c.workspace_id = $1 AND c.name = $2)",
        )
        .bind(workspace_id)
        .bind(consumer_name)
        .fetch_one(&self.pool)
        .await?;
        if !arrived {
            return Ok(());
        }
        let mut transaction = self.pool.begin().await?;
        let consumer: EventConsumer = sqlx::query_as(
            "SELECT id, workspace_id, name, watermark FROM event_consumers WHERE workspace_id = $1 AND name = $2 FOR UPDATE",
        )
        .bind(workspace_id).bind(consumer_name).fetch_one(&mut *transaction).await?;
        // Bound both the scan and the inserts. Every event in this sequence
        // window has been considered before its final sequence becomes the
        // watermark; matching events get a durable receipt and task first.
        let sequences: Vec<i64> = sqlx::query_scalar(
            "SELECT sequence FROM domain_events WHERE workspace_id = $1 AND sequence > $2 ORDER BY sequence LIMIT $3",
        )
        .bind(workspace_id).bind(consumer.watermark).bind(EVENT_DELIVERY_MATERIALIZATION_BATCH_SIZE)
        .fetch_all(&mut *transaction).await?;
        let Some(max_sequence) = sequences.last().copied() else {
            transaction.commit().await?;
            return Ok(());
        };
        let seeds: Vec<EventTaskSeed> = sqlx::query_as(
            "SELECT e.id AS event_id, e.workspace_id, e.correlation_id, e.causation_id FROM domain_events e WHERE e.workspace_id = $1 AND e.sequence > $2 AND e.sequence <= $3 AND e.event_type = ANY($4) AND NOT EXISTS (SELECT 1 FROM event_deliveries d WHERE d.consumer_id = $5 AND d.event_id = e.id) ORDER BY e.sequence",
        )
        .bind(workspace_id).bind(consumer.watermark).bind(max_sequence).bind(&event_types).bind(consumer.id)
        .fetch_all(&mut *transaction).await?;
        self.enqueue_event_delivery_tasks(&mut transaction, consumer.id, seeds)
            .await?;
        sqlx::query("UPDATE event_consumers SET watermark = $2, updated_at = clock_timestamp() WHERE id = $1 AND workspace_id = $3")
            .bind(consumer.id).bind(max_sequence).bind(workspace_id).execute(&mut *transaction).await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Creates each seed's delivery receipt and its task envelope; one
    /// statement for the whole batch.
    async fn enqueue_event_delivery_tasks(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        consumer_id: Uuid,
        seeds: Vec<EventTaskSeed>,
    ) -> Result<(), RepositoryError> {
        let mut workspace_ids = Vec::with_capacity(seeds.len());
        let mut delivery_ids = Vec::with_capacity(seeds.len());
        let mut task_ids = Vec::with_capacity(seeds.len());
        let mut event_ids = Vec::with_capacity(seeds.len());
        let mut correlation_ids = Vec::with_capacity(seeds.len());
        let mut causation_ids = Vec::with_capacity(seeds.len());
        for seed in seeds {
            workspace_ids.push(seed.workspace_id);
            delivery_ids.push(Uuid::new_v4());
            task_ids.push(Uuid::new_v4());
            event_ids.push(seed.event_id);
            correlation_ids.push(seed.correlation_id);
            causation_ids.push(seed.causation_id);
        }
        if event_ids.is_empty() {
            return Ok(());
        }
        let kind = TaskKind::EventDeliveryV1;
        sqlx::query(
            "WITH seeds AS (SELECT * FROM UNNEST($1::uuid[], $2::uuid[], $3::uuid[], $4::uuid[], $5::uuid[], $6::uuid[]) AS s(workspace_id, delivery_id, task_id, event_id, correlation_id, causation_id)), service AS (INSERT INTO task_workspace_service (workspace_id) SELECT DISTINCT workspace_id FROM seeds ON CONFLICT (workspace_id) DO NOTHING), queued AS (INSERT INTO tasks (id, workspace_id, kind, envelope_version, subject_id, generation, payload, max_failures, correlation_id, causation_id) SELECT task_id, workspace_id, $8, 1, delivery_id, 0, jsonb_build_object('consumer_id', $7::text, 'event_id', event_id::text), $9, correlation_id, causation_id FROM seeds) INSERT INTO event_deliveries (consumer_id, event_id, id, task_id) SELECT $7, event_id, delivery_id, task_id FROM seeds",
        )
        .bind(&workspace_ids)
        .bind(&delivery_ids)
        .bind(&task_ids)
        .bind(&event_ids)
        .bind(&correlation_ids)
        .bind(&causation_ids)
        .bind(consumer_id)
        .bind(kind.as_str())
        .bind(kind.policy().max_failures)
        .execute(&mut **transaction)
        .await?;
        Ok(())
    }

    /// [`Self::claim_event_deliveries`] for one delivery.
    pub async fn claim_event_delivery(
        &self,
        consumer_name: &str,
        event_types: &[&str],
        lease_owner: &str,
        lease_duration: Duration,
    ) -> Result<Option<EventDelivery>, RepositoryError> {
        Ok(self
            .claim_event_deliveries(consumer_name, event_types, lease_owner, lease_duration, 1)
            .await?
            .pop())
    }

    /// Advances the consumer watermark, creates deliveries for supported event
    /// versions, and leases up to `limit` eligible deliveries under one lease
    /// owner, in claim order (when they became due, then event id). This
    /// legacy claimer remains for non-extension intake handlers during their
    /// separate cutovers; task-linked deliveries are never leased here.
    ///
    /// Both steps commit together, so a batch costs one commit. The consumer
    /// row is locked, and the watermark written, only when an event arrived
    /// after it; an idle claim writes nothing. Every leased delivery counts
    /// one attempt; [`Self::release_event_deliveries`] gives back the ones a
    /// dispatcher did not get to.
    pub async fn claim_event_deliveries(
        &self,
        consumer_name: &str,
        event_types: &[&str],
        lease_owner: &str,
        lease_duration: Duration,
        limit: usize,
    ) -> Result<Vec<EventDelivery>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let event_types: Vec<String> = event_types
            .iter()
            .map(|value| (*value).to_owned())
            .collect();
        let mut transaction = self.pool.begin().await?;
        sqlx::query(
            "WITH consumer AS (SELECT c.id, c.watermark FROM event_consumers c WHERE c.workspace_id = $1 AND c.name = $2 AND EXISTS (SELECT 1 FROM domain_events e WHERE e.workspace_id = $1 AND e.sequence > c.watermark) FOR UPDATE), latest AS (SELECT c.id, c.watermark, (SELECT max(e.sequence) FROM domain_events e WHERE e.workspace_id = $1 AND e.sequence > c.watermark) AS max_sequence FROM consumer c), inserted AS (INSERT INTO event_deliveries (consumer_id, event_id) SELECT l.id, e.id FROM latest l JOIN domain_events e ON e.workspace_id = $1 AND e.sequence > l.watermark AND e.sequence <= l.max_sequence AND e.event_type = ANY($3) ORDER BY e.sequence ON CONFLICT DO NOTHING) UPDATE event_consumers ec SET watermark = l.max_sequence, updated_at = clock_timestamp() FROM latest l WHERE ec.id = l.id AND l.max_sequence IS NOT NULL",
        )
        .bind(workspace_id)
        .bind(consumer_name)
        .bind(&event_types)
        .execute(&mut *transaction)
        .await?;
        let rows = sqlx::query_as::<_, EventDeliveryRow>(
            "WITH candidate AS (SELECT d.consumer_id, d.event_id FROM event_deliveries d JOIN event_consumers c ON c.id = d.consumer_id WHERE c.workspace_id = $1 AND c.name = $2 AND d.task_id IS NULL AND ((d.status = 'pending' AND d.next_attempt_at <= clock_timestamp()) OR (d.status = 'leased' AND d.lease_until <= clock_timestamp())) ORDER BY d.next_attempt_at, d.event_id FOR UPDATE OF d SKIP LOCKED LIMIT $5), leased AS (UPDATE event_deliveries d SET status = 'leased', attempts = d.attempts + 1, lease_owner = $3, lease_until = clock_timestamp() + ($4 * interval '1 millisecond'), last_error = NULL FROM candidate c WHERE d.consumer_id = c.consumer_id AND d.event_id = c.event_id RETURNING d.consumer_id, d.event_id, d.attempts, d.next_attempt_at) SELECT l.consumer_id, l.event_id, l.attempts, e.id, e.sequence, e.workspace_id, e.occurred_at, e.event_type, e.aggregate_kind, e.aggregate_id, e.correlation_id, e.causation_id, e.source_kind, e.source_name, e.metadata, e.payload FROM leased l JOIN domain_events e ON e.id = l.event_id ORDER BY l.next_attempt_at, l.event_id",
        )
        .bind(workspace_id)
        .bind(consumer_name)
        .bind(lease_owner)
        .bind(lease_duration.as_millis() as i64)
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let mut delivery: EventDelivery = row.into();
                delivery.lease_owner = lease_owner.to_owned();
                delivery
            })
            .collect())
    }

    /// Claims the delivery receipt under the same token as the shared task.
    /// A stale task can neither invoke extensions nor mutate its receipt.
    pub async fn begin_task_event_delivery(
        &self,
        task: &super::ClaimedTask,
    ) -> Result<Option<TaskEventDelivery>, RepositoryError> {
        let row: Option<TaskEventDeliveryRow> = sqlx::query_as(
            // no-workspace-filter: the task join is fenced by the id and lease token of a task this worker claimed
            "WITH receipt AS (UPDATE event_deliveries d SET status = 'leased', attempts = $4, lease_owner = $2, lease_until = $5 FROM tasks t WHERE d.id = $1 AND d.task_id = t.id AND t.id = $3 AND t.status = 'leased' AND t.lease_owner = $2 AND t.lease_token = $6 AND t.lease_until > now() AND d.status <> 'completed' RETURNING d.id, d.event_id) SELECT r.id AS delivery_id, e.id, e.sequence, e.workspace_id, e.occurred_at, e.event_type, e.aggregate_kind, e.aggregate_id, e.correlation_id, e.causation_id, e.source_kind, e.source_name, e.metadata, e.payload FROM receipt r JOIN domain_events e ON e.id = r.event_id",
        )
        .bind(task.subject_id).bind(&task.lease_owner).bind(task.id).bind(task.attempts).bind(task.lease_until).bind(task.lease_token)
        .fetch_optional(&self.pool).await?;
        Ok(row.map(Into::into))
    }

    /// Completes the delivery receipt only while the executing task's exact
    /// lease token remains valid. The worker then token-fences task completion.
    pub async fn complete_task_event_delivery(
        &self,
        task: &super::ClaimedTask,
    ) -> Result<(), RepositoryError> {
        // no-workspace-filter: the task join is fenced by the id and lease token of a task this worker claimed
        let changed = sqlx::query("UPDATE event_deliveries d SET status = 'completed', completed_at = clock_timestamp(), lease_owner = NULL, lease_until = NULL FROM tasks t WHERE d.id = $1 AND d.task_id = t.id AND t.id = $2 AND t.status = 'leased' AND t.lease_owner = $3 AND t.lease_token = $4 AND t.lease_until > now()")
            .bind(task.subject_id).bind(task.id).bind(&task.lease_owner).bind(task.lease_token)
            .execute(&self.pool).await?.rows_affected();
        if changed == 1 {
            Ok(())
        } else {
            Err(super::RepositoryError::Task(super::TaskError::LeaseLost))
        }
    }

    pub async fn complete_event_delivery(
        &self,
        delivery: &EventDelivery,
    ) -> Result<(), RepositoryError> {
        sqlx::query("UPDATE event_deliveries SET status = 'completed', completed_at = clock_timestamp(), lease_owner = NULL, lease_until = NULL WHERE consumer_id = $1 AND event_id = $2 AND status = 'leased' AND lease_owner = $3")
            .bind(delivery.consumer_id)
            .bind(delivery.event_id)
            .bind(&delivery.lease_owner)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Acknowledges several leased deliveries in one statement. Like
    /// [`Self::complete_event_delivery`], a delivery whose lease another
    /// worker now owns is left alone.
    pub async fn complete_event_deliveries(
        &self,
        deliveries: &[EventDelivery],
    ) -> Result<(), RepositoryError> {
        if deliveries.is_empty() {
            return Ok(());
        }
        let (consumer_ids, event_ids, lease_owners) = delivery_keys(deliveries);
        sqlx::query("UPDATE event_deliveries d SET status = 'completed', completed_at = clock_timestamp(), lease_owner = NULL, lease_until = NULL FROM UNNEST($1::uuid[], $2::uuid[], $3::text[]) AS k(consumer_id, event_id, lease_owner) WHERE d.consumer_id = k.consumer_id AND d.event_id = k.event_id AND d.status = 'leased' AND d.lease_owner = k.lease_owner")
            .bind(consumer_ids)
            .bind(event_ids)
            .bind(lease_owners)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Returns claimed deliveries that were never handed to their handler:
    /// they become pending again, keep their place in the claim order, and
    /// get back the attempt their claim counted. A delivery whose lease
    /// another worker now owns is left alone.
    pub async fn release_event_deliveries(
        &self,
        deliveries: &[EventDelivery],
    ) -> Result<(), RepositoryError> {
        if deliveries.is_empty() {
            return Ok(());
        }
        let (consumer_ids, event_ids, lease_owners) = delivery_keys(deliveries);
        sqlx::query("UPDATE event_deliveries d SET status = 'pending', attempts = d.attempts - 1, lease_owner = NULL, lease_until = NULL FROM UNNEST($1::uuid[], $2::uuid[], $3::text[]) AS k(consumer_id, event_id, lease_owner) WHERE d.consumer_id = k.consumer_id AND d.event_id = k.event_id AND d.status = 'leased' AND d.lease_owner = k.lease_owner")
            .bind(consumer_ids)
            .bind(event_ids)
            .bind(lease_owners)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn retry_event_delivery(
        &self,
        delivery: &EventDelivery,
        error: &str,
        delay: Duration,
        max_attempts: i32,
    ) -> Result<(), RepositoryError> {
        sqlx::query("UPDATE event_deliveries SET status = CASE WHEN attempts >= $6 THEN 'dead_letter' ELSE 'pending' END, next_attempt_at = CASE WHEN attempts >= $6 THEN next_attempt_at ELSE clock_timestamp() + ($3 * interval '1 millisecond') END, failed_at = clock_timestamp(), last_error = $4, lease_owner = NULL, lease_until = NULL WHERE consumer_id = $1 AND event_id = $2 AND status = 'leased' AND lease_owner = $5")
            .bind(delivery.consumer_id)
            .bind(delivery.event_id)
            .bind(delay.as_millis() as i64)
            .bind(error)
            .bind(&delivery.lease_owner)
            .bind(max_attempts)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

/// The key and lease owner of each delivery, as parallel arrays.
fn delivery_keys(deliveries: &[EventDelivery]) -> (Vec<Uuid>, Vec<Uuid>, Vec<&str>) {
    let mut consumer_ids = Vec::with_capacity(deliveries.len());
    let mut event_ids = Vec::with_capacity(deliveries.len());
    let mut lease_owners = Vec::with_capacity(deliveries.len());
    for delivery in deliveries {
        consumer_ids.push(delivery.consumer_id);
        event_ids.push(delivery.event_id);
        lease_owners.push(delivery.lease_owner.as_str());
    }
    (consumer_ids, event_ids, lease_owners)
}

#[derive(Debug, serde::Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct FailedEventDelivery {
    pub consumer_id: Uuid,
    pub event_id: Uuid,
    pub consumer_name: String,
    pub event_type: String,
    pub attempts: i32,
    pub failed_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

impl AttricatRepository {
    pub async fn list_failed_event_deliveries(
        &self,
    ) -> Result<Vec<FailedEventDelivery>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        Ok(sqlx::query_as("SELECT d.consumer_id, d.event_id, c.name AS consumer_name, e.event_type, COALESCE(t.attempts, d.attempts) AS attempts, COALESCE(t.failed_at, d.failed_at) AS failed_at, COALESCE(t.last_error_message, d.last_error) AS last_error FROM event_deliveries d JOIN event_consumers c ON c.id = d.consumer_id JOIN domain_events e ON e.id = d.event_id LEFT JOIN tasks t ON t.id = d.task_id WHERE c.workspace_id = $1 AND (d.status = 'dead_letter' OR t.status = 'dead_letter') ORDER BY COALESCE(t.failed_at, d.failed_at) DESC NULLS LAST")
            .bind(workspace_id).fetch_all(&self.pool).await?)
    }

    /// Counts deliveries by state for dispatcher queue-health metrics.
    pub async fn event_delivery_health(&self) -> Result<Vec<(String, i64)>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        Ok(sqlx::query_as("SELECT CASE t.status WHEN 'queued' THEN 'pending' WHEN 'leased' THEN 'leased' WHEN 'succeeded' THEN 'completed' WHEN 'dead_letter' THEN 'dead_letter' ELSE d.status END AS status, count(*) FROM event_deliveries d JOIN event_consumers c ON c.id = d.consumer_id LEFT JOIN tasks t ON t.id = d.task_id WHERE c.workspace_id = $1 GROUP BY CASE t.status WHEN 'queued' THEN 'pending' WHEN 'leased' THEN 'leased' WHEN 'succeeded' THEN 'completed' WHEN 'dead_letter' THEN 'dead_letter' ELSE d.status END")
            .bind(workspace_id)
            .fetch_all(&self.pool)
            .await?)
    }

    /// Delivery counts per consumer and status for this workspace, using the
    /// same status mapping as [`Self::event_delivery_health`].
    pub async fn event_delivery_health_by_consumer(
        &self,
    ) -> Result<Vec<(String, String, i64)>, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        Ok(sqlx::query_as("SELECT c.name, CASE t.status WHEN 'queued' THEN 'pending' WHEN 'leased' THEN 'leased' WHEN 'succeeded' THEN 'completed' WHEN 'dead_letter' THEN 'dead_letter' ELSE d.status END AS status, count(*) FROM event_deliveries d JOIN event_consumers c ON c.id = d.consumer_id LEFT JOIN tasks t ON t.id = d.task_id WHERE c.workspace_id = $1 GROUP BY 1, 2")
            .bind(workspace_id)
            .fetch_all(&self.pool)
            .await?)
    }

    /// Reactivates only a terminal delivery; domain event facts are never modified.
    pub async fn replay_event_delivery(
        &self,
        consumer_id: Uuid,
        event_id: Uuid,
    ) -> Result<bool, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let mut transaction = self.pool.begin().await?;
        let delivery: Option<(Option<Uuid>,)> = sqlx::query_as("SELECT d.task_id FROM event_deliveries d JOIN event_consumers c ON c.id = d.consumer_id LEFT JOIN tasks t ON t.id = d.task_id WHERE d.consumer_id = $1 AND d.event_id = $2 AND c.workspace_id = $3 AND (d.status = 'dead_letter' OR t.status = 'dead_letter') FOR UPDATE OF d")
            .bind(consumer_id).bind(event_id).bind(workspace_id).fetch_optional(&mut *transaction).await?;
        let Some((task_id,)) = delivery else {
            transaction.rollback().await?;
            return Ok(false);
        };
        let Some(task_id) = task_id else {
            sqlx::query("UPDATE event_deliveries SET status = 'pending', next_attempt_at = clock_timestamp(), lease_owner = NULL, lease_until = NULL, failed_at = NULL, last_error = NULL WHERE consumer_id = $1 AND event_id = $2 AND status = 'dead_letter'")
                .bind(consumer_id).bind(event_id).execute(&mut *transaction).await?;
            transaction.commit().await?;
            return Ok(true);
        };
        let Some(next_task_id) = self.replay_task(&mut transaction, task_id).await? else {
            transaction.rollback().await?;
            return Ok(false);
        };
        sqlx::query("UPDATE event_deliveries SET task_id = $3, status = 'pending', next_attempt_at = clock_timestamp(), lease_owner = NULL, lease_until = NULL, failed_at = NULL, last_error = NULL WHERE consumer_id = $1 AND event_id = $2")
            .bind(consumer_id).bind(event_id).bind(next_task_id).execute(&mut *transaction).await?;
        transaction.commit().await?;
        Ok(true)
    }
}

impl<S: super::RepositoryScope> AttricatRepository<S> {
    /// Workspaces whose background work runs: neither deleted nor
    /// suspended. Schedules, event intake and extension coordination of a
    /// suspended workspace wait until it is resumed.
    pub async fn active_workspace_ids(&self) -> Result<Vec<Uuid>, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT id FROM workspaces WHERE deleted_at IS NULL AND suspended_at IS NULL",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// [`Self::active_workspace_ids`] shared by the background loops of one
    /// process and refreshed every few seconds: a new or deleted workspace
    /// is picked up within that time.
    pub async fn polled_workspace_ids(&self) -> Result<Arc<Vec<Uuid>>, RepositoryError> {
        self.cache
            .fetch(
                CacheKey::new("active_workspaces", &[]),
                &[],
                Policy::Ttl {
                    fresh: POLLED_WORKSPACE_IDS_TTL,
                    stale: POLLED_WORKSPACE_IDS_TTL,
                },
                || self.active_workspace_ids(),
            )
            .await
    }

    /// Workspaces with an event after `consumer_name`'s watermark. A
    /// background loop asks this once per pass instead of asking every
    /// workspace, so an idle installation with many workspaces costs one
    /// query per pass rather than one or two per workspace.
    pub async fn workspaces_with_unread_events(
        &self,
        consumer_name: &str,
    ) -> Result<HashSet<Uuid>, RepositoryError> {
        Ok(sqlx::query_scalar(
            // no-workspace-filter: background scheduling returns only workspace ids; each is then visited through a workspace-scoped repository
            "SELECT c.workspace_id FROM event_consumers c WHERE c.name = $1 AND EXISTS (SELECT 1 FROM domain_events e WHERE e.workspace_id = c.workspace_id AND e.sequence > c.watermark)",
        )
        .bind(consumer_name)
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .collect())
    }

    /// Workspaces where `consumer_name` has a delivery that
    /// [`AttricatRepository::claim_event_delivery`] would claim now: one due
    /// for its first or next attempt, or one whose lease ran out.
    pub async fn workspaces_with_claimable_deliveries(
        &self,
        consumer_name: &str,
    ) -> Result<HashSet<Uuid>, RepositoryError> {
        Ok(sqlx::query_scalar(
            // no-workspace-filter: background scheduling returns only workspace ids; each is then visited through a workspace-scoped repository
            "SELECT c.workspace_id FROM event_consumers c WHERE c.name = $1 AND EXISTS (SELECT 1 FROM event_deliveries d WHERE d.consumer_id = c.id AND d.task_id IS NULL AND ((d.status = 'pending' AND d.next_attempt_at <= clock_timestamp()) OR (d.status = 'leased' AND d.lease_until <= clock_timestamp())))",
        )
        .bind(consumer_name)
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .collect())
    }
}

impl AttricatRepository {
    /// The highest outbox sequence of this repository's workspace.
    pub async fn latest_event_sequence(&self) -> Result<i64, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT COALESCE(max(sequence), 0) FROM domain_events WHERE workspace_id = $1",
        )
        .bind(self.workspace_id.0)
        .fetch_one(&self.pool)
        .await?)
    }
}
