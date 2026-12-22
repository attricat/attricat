//! Durable HTTP transfer records contain no URLs, headers or credentials.
//! Deliveries and exchanges are recorded *before* I/O. A crash after that
//! point has an uncertain outcome and the host will never automatically send
//! it again.
use super::extension_operation_artifacts::{
    ARTIFACT_COLUMNS, MAX_OPERATION_ARTIFACT_BYTES, MAX_OPERATION_RUN_ARTIFACT_BYTES,
    MAX_OPERATION_WORKSPACE_ARTIFACT_BYTES, valid_artifact_media_type,
};
use super::{AttricatRepository, ExtensionOperationArtifact, RepositoryError};
use attricat_domain::states::{HttpDeliveryState, HttpExchangeState};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

const MAX_HTTP_INPUT_BYTES: i64 = 16 * 1024 * 1024;
/// Where inputs the host writes for a run (transfers, exchanges, opened
/// record files) are stored.
pub(super) const HTTP_INPUT_KEY_PREFIX: &str = "extension-operation-http-inputs/v1/";

fn denied() -> RepositoryError {
    RepositoryError::InvalidExtension("HTTP transfer is not authorized".into())
}

/// `ExtensionHttpDelivery::kind`: a `deliver-output` transfer.
const DELIVERY_KIND: &str = "delivery";
/// `ExtensionHttpDelivery::kind`: an `exchange-v1` transfer.
const EXCHANGE_KIND: &str = "exchange";

#[derive(Debug, Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct ExtensionHttpDelivery {
    pub id: Uuid,
    /// `delivery` or `exchange`.
    pub kind: String,
    /// The delivery or exchange key.
    pub delivery_key: String,
    #[sqlx(try_from = "String")]
    pub state: HttpDeliveryState,
    pub http_status: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub struct CompletedHttpInput<'a> {
    pub transfer_key: &'a str,
    pub request_digest: &'a str,
    pub source_etag: Option<&'a str>,
    pub length: i64,
    pub sha256: &'a str,
}

/// A recorded exchange; `Send` is one this call starts.
#[derive(Debug)]
pub enum ExchangeState {
    Send(Uuid),
    Completed {
        status: u16,
        headers: Value,
        artifact_id: Option<Uuid>,
    },
    TooLarge(u16),
    Uncertain,
}

#[derive(Debug)]
pub enum DeliveryState {
    Send(Uuid),
    Succeeded(u16),
    Failed(u16),
    Uncertain,
}

impl AttricatRepository {
    pub async fn list_extension_http_deliveries(
        &self,
        run: Uuid,
    ) -> Result<Vec<ExtensionHttpDelivery>, RepositoryError> {
        // An answered exchange succeeded or failed by its status, whether or
        // not its body was kept.
        sqlx::query_as("SELECT * FROM (SELECT d.id,$3::text AS kind,d.delivery_key,d.state,d.http_status,d.created_at,d.updated_at FROM extension_operation_http_deliveries d JOIN extension_operation_runs r ON r.id=d.operation_run_id AND r.workspace_id=d.workspace_id WHERE d.operation_run_id=$1 AND d.workspace_id=$2 UNION ALL SELECT e.id,$4::text,e.exchange_key,CASE WHEN e.http_status IS NULL THEN $5 WHEN e.http_status BETWEEN 200 AND 299 THEN $6 ELSE $7 END,e.http_status,e.created_at,e.updated_at FROM extension_operation_http_exchanges e JOIN extension_operation_runs r ON r.id=e.operation_run_id AND r.workspace_id=e.workspace_id WHERE e.operation_run_id=$1 AND e.workspace_id=$2) history ORDER BY created_at DESC LIMIT 100")
            .bind(run).bind(self.workspace_id()).bind(DELIVERY_KIND).bind(EXCHANGE_KIND)
            .bind(HttpDeliveryState::Uncertain.as_str()).bind(HttpDeliveryState::Succeeded.as_str()).bind(HttpDeliveryState::Failed.as_str())
            .fetch_all(&self.pool).await.map_err(Into::into)
    }

    pub async fn previous_extension_http_input(
        &self,
        run: Uuid,
        key: &str,
        digest: &str,
    ) -> Result<Option<(Uuid, Option<String>)>, RepositoryError> {
        let row: Option<(Uuid,Option<String>,String)> = sqlx::query_as("SELECT i.artifact_id,i.source_etag,i.request_digest FROM extension_operation_http_inputs i JOIN extension_operation_artifacts a ON a.id=i.artifact_id WHERE i.workspace_id=$1 AND i.operation_run_id=$2 AND i.transfer_key=$3 AND a.state='completed'")
            .bind(self.workspace_id()).bind(run).bind(key).fetch_optional(&self.pool).await?;
        match row {
            Some((_, _, stored)) if stored != digest => Err(denied()),
            Some((id, etag, _)) => Ok(Some((id, etag))),
            None => Ok(None),
        }
    }

    pub async fn begin_extension_http_input(
        &self,
        run: Uuid,
        extension: &str,
        release: Uuid,
        max_bytes: i64,
        media_type: &str,
    ) -> Result<ExtensionOperationArtifact, RepositoryError> {
        self.begin_input_artifact(
            run,
            extension,
            release,
            max_bytes,
            MAX_HTTP_INPUT_BYTES,
            media_type,
        )
        .await
    }

    /// Reserves an input artifact for an exchange's response body, which may
    /// be as large as one artifact's quota.
    pub async fn begin_extension_exchange_response(
        &self,
        run: Uuid,
        extension: &str,
        release: Uuid,
        max_bytes: i64,
        media_type: &str,
    ) -> Result<ExtensionOperationArtifact, RepositoryError> {
        self.begin_input_artifact(
            run,
            extension,
            release,
            max_bytes,
            MAX_OPERATION_ARTIFACT_BYTES,
            media_type,
        )
        .await
    }

    /// Reserves `max_bytes` (at most `limit`) of the run's and workspace's
    /// artifact quotas for an input the host is about to write.
    async fn begin_input_artifact(
        &self,
        run: Uuid,
        extension: &str,
        release: Uuid,
        max_bytes: i64,
        limit: i64,
        media_type: &str,
    ) -> Result<ExtensionOperationArtifact, RepositoryError> {
        if max_bytes <= 0 || max_bytes > limit || !valid_artifact_media_type(media_type) {
            return Err(denied());
        }
        let mut tx = self.pool.begin().await?;
        self.lock_artifact_quota(&mut tx).await?;
        self.ensure_task_fence(&mut tx).await?;
        let active: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM extension_operation_runs WHERE workspace_id=$1 AND id=$2 AND extension_id=$3 AND installed_release_id=$4 AND status='leased')")
            .bind(self.workspace_id()).bind(run).bind(extension).bind(release).fetch_one(&mut *tx).await?;
        if !active {
            return Err(denied());
        }
        let (workspace_bytes, run_bytes) = self.live_artifact_bytes(&mut tx, run).await?;
        if workspace_bytes + max_bytes > MAX_OPERATION_WORKSPACE_ARTIFACT_BYTES
            || run_bytes + max_bytes > MAX_OPERATION_RUN_ARTIFACT_BYTES
        {
            return Err(denied());
        }
        let artifact: ExtensionOperationArtifact = sqlx::query_as(AssertSqlSafe(format!("INSERT INTO extension_operation_artifacts AS a(id,workspace_id,extension_id,installed_release_id,operation_run_id,direction,state,media_type,content_length,object_key) VALUES($1,$2,$3,$4,$5,'input','incomplete',$6,$7,$8) RETURNING {ARTIFACT_COLUMNS}")))
            .bind(Uuid::new_v4()).bind(self.workspace_id()).bind(extension).bind(release).bind(run).bind(media_type).bind(max_bytes)
            .bind(format!("{HTTP_INPUT_KEY_PREFIX}{}", Uuid::new_v4())).fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(artifact)
    }

    pub async fn complete_extension_http_input(
        &self,
        artifact: Uuid,
        run: Uuid,
        input: CompletedHttpInput<'_>,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        self.complete_input_artifact(&mut tx, artifact, run, input.length, input.sha256)
            .await?;
        sqlx::query("INSERT INTO extension_operation_http_inputs(workspace_id,operation_run_id,transfer_key,artifact_id,source_etag,request_digest) VALUES($1,$2,$3,$4,$5,$6)")
            .bind(self.workspace_id()).bind(run).bind(input.transfer_key).bind(artifact).bind(input.source_etag).bind(input.request_digest).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn abort_extension_http_input(
        &self,
        artifact: Uuid,
        run: Uuid,
    ) -> Result<(), RepositoryError> {
        sqlx::query("UPDATE extension_operation_artifacts SET state='aborted',aborted_at=clock_timestamp(),updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND operation_run_id=$3 AND direction='input' AND state='incomplete'")
            .bind(artifact).bind(self.workspace_id()).bind(run).execute(&self.pool).await?;
        Ok(())
    }

    /// The recorded state of a delivery key, without starting a delivery.
    /// A replay returns it before spending a request budget or a token.
    pub async fn previous_extension_http_delivery(
        &self,
        run: Uuid,
        key: &str,
        destination_digest: &str,
    ) -> Result<Option<DeliveryState>, RepositoryError> {
        let existing: Option<(String, String, Option<i32>)> = sqlx::query_as("SELECT destination_digest,state,http_status FROM extension_operation_http_deliveries WHERE operation_run_id=$1 AND workspace_id=$2 AND delivery_key=$3")
            .bind(run).bind(self.workspace_id()).bind(key).fetch_optional(&self.pool).await?;
        existing
            .map(|(digest, state, status)| {
                delivery_state(&digest, destination_digest, &state, status)
            })
            .transpose()
    }

    pub async fn begin_extension_http_delivery(
        &self,
        run: Uuid,
        key: &str,
        artifact: Uuid,
        destination_digest: &str,
    ) -> Result<DeliveryState, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        // Outputs and completed inputs (an opened record file) can be delivered.
        self.ensure_sendable_artifact(&mut tx, run, artifact)
            .await?;
        let existing: Option<(String,String,Option<i32>)> = sqlx::query_as("SELECT destination_digest,state,http_status FROM extension_operation_http_deliveries WHERE operation_run_id=$1 AND workspace_id=$2 AND delivery_key=$3")
            .bind(run).bind(self.workspace_id()).bind(key).fetch_optional(&mut *tx).await?;
        if let Some((digest, state, status)) = existing {
            return delivery_state(&digest, destination_digest, &state, status);
        }
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO extension_operation_http_deliveries(id,workspace_id,operation_run_id,delivery_key,artifact_id,destination_digest) VALUES($1,$2,$3,$4,$5,$6)")
            .bind(id).bind(self.workspace_id()).bind(run).bind(key).bind(artifact).bind(destination_digest).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(DeliveryState::Send(id))
    }

    /// Forgets a sent delivery the destination refused as unauthorized
    /// (401), so the same key is sent again with a fresh token instead of
    /// replaying the refusal. Nothing was applied, so resending is safe.
    pub async fn forget_extension_http_delivery(&self, id: Uuid) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        sqlx::query("DELETE FROM extension_operation_http_deliveries WHERE id=$1 AND workspace_id=$2 AND state='uncertain'")
            .bind(id).bind(self.workspace_id()).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn complete_extension_http_delivery(
        &self,
        id: Uuid,
        status: u16,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        sqlx::query("UPDATE extension_operation_http_deliveries SET state=$3,http_status=$4,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND state='uncertain'")
            .bind(id).bind(self.workspace_id()).bind(if reqwest::StatusCode::from_u16(status).is_ok_and(|status| status.is_success()) { HttpDeliveryState::Succeeded } else { HttpDeliveryState::Failed }.as_str()).bind(i32::from(status)).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Refuses to send anything but a completed artifact of a leased run.
    async fn ensure_sendable_artifact(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        run: Uuid,
        artifact: Uuid,
    ) -> Result<(), RepositoryError> {
        let valid: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM extension_operation_runs r JOIN extension_operation_artifacts a ON a.operation_run_id=r.id WHERE r.id=$1 AND r.workspace_id=$2 AND r.status='leased' AND a.id=$3 AND a.state='completed')")
            .bind(run).bind(self.workspace_id()).bind(artifact).fetch_one(&mut **tx).await?;
        if !valid {
            return Err(denied());
        }
        Ok(())
    }

    /// Completes a reserved input with its final length and checksum; the
    /// unused part of its reservation returns to the quotas.
    async fn complete_input_artifact(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        artifact: Uuid,
        run: Uuid,
        length: i64,
        sha256: &str,
    ) -> Result<(), RepositoryError> {
        let row: Option<Uuid> = sqlx::query_scalar("UPDATE extension_operation_artifacts SET state='completed',content_length=$4,checksum_sha256=$5,completed_at=clock_timestamp(),updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND operation_run_id=$3 AND direction='input' AND state='incomplete' AND content_length >= $4 AND EXISTS(SELECT 1 FROM extension_operation_runs WHERE id=$3 AND workspace_id=$2 AND status='leased') RETURNING id")
            .bind(artifact).bind(self.workspace_id()).bind(run).bind(length).bind(sha256).fetch_optional(&mut **tx).await?;
        row.map(|_| ()).ok_or_else(denied)
    }

    /// The recorded state of an exchange key, without starting one, so a
    /// replay spends no request budget or token. The same key with another
    /// request is refused.
    pub async fn previous_extension_http_exchange(
        &self,
        run: Uuid,
        key: &str,
        digest: &str,
    ) -> Result<Option<ExchangeState>, RepositoryError> {
        let row: Option<ExchangeRow> = sqlx::query_as("SELECT request_digest,state,http_status,response_headers,response_artifact_id FROM extension_operation_http_exchanges WHERE operation_run_id=$1 AND workspace_id=$2 AND exchange_key=$3")
            .bind(run).bind(self.workspace_id()).bind(key).fetch_optional(&self.pool).await?;
        row.map(|row| row.state(digest)).transpose()
    }

    /// Records an exchange as uncertain before any network I/O; a crash
    /// after this point never sends it again. Returns the recorded state
    /// when the key was already used.
    pub async fn begin_extension_http_exchange(
        &self,
        run: Uuid,
        key: &str,
        request_artifact: Uuid,
        digest: &str,
    ) -> Result<ExchangeState, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        self.ensure_sendable_artifact(&mut tx, run, request_artifact)
            .await?;
        let existing: Option<ExchangeRow> = sqlx::query_as("SELECT request_digest,state,http_status,response_headers,response_artifact_id FROM extension_operation_http_exchanges WHERE operation_run_id=$1 AND workspace_id=$2 AND exchange_key=$3 FOR UPDATE")
            .bind(run).bind(self.workspace_id()).bind(key).fetch_optional(&mut *tx).await?;
        if let Some(row) = existing {
            return row.state(digest);
        }
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO extension_operation_http_exchanges(id,workspace_id,operation_run_id,exchange_key,request_artifact_id,request_digest) VALUES($1,$2,$3,$4,$5,$6)")
            .bind(id).bind(self.workspace_id()).bind(run).bind(key).bind(request_artifact).bind(digest).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(ExchangeState::Send(id))
    }

    /// Forgets an exchange that provably applied nothing (the connection
    /// failed, or a connection's token was refused), so it may be sent again.
    pub async fn forget_extension_http_exchange(&self, id: Uuid) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        sqlx::query("DELETE FROM extension_operation_http_exchanges WHERE id=$1 AND workspace_id=$2 AND state='uncertain'")
            .bind(id).bind(self.workspace_id()).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Records an answered exchange, completing the input that holds its
    /// body (`response` = artifact, length and SHA-256) in the same
    /// transaction.
    pub async fn complete_extension_http_exchange(
        &self,
        id: Uuid,
        run: Uuid,
        status: u16,
        headers: &Value,
        response: Option<(Uuid, i64, &str)>,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        if let Some((artifact, length, sha256)) = response {
            self.complete_input_artifact(&mut tx, artifact, run, length, sha256)
                .await?;
        }
        let updated = sqlx::query("UPDATE extension_operation_http_exchanges SET state=$3,http_status=$4,response_headers=$5,response_artifact_id=$6,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND state='uncertain'")
            .bind(id).bind(self.workspace_id()).bind(HttpExchangeState::Completed.as_str()).bind(i32::from(status)).bind(headers).bind(response.map(|(artifact, _, _)| artifact))
            .execute(&mut *tx).await?;
        if updated.rows_affected() != 1 {
            return Err(denied());
        }
        tx.commit().await?;
        Ok(())
    }

    /// Records an exchange answered with a body larger than its rule allows.
    /// The request applied, so it is never sent again.
    pub async fn exchange_response_too_large(
        &self,
        id: Uuid,
        status: u16,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        self.ensure_task_fence(&mut tx).await?;
        sqlx::query("UPDATE extension_operation_http_exchanges SET state=$3,http_status=$4,updated_at=clock_timestamp() WHERE id=$1 AND workspace_id=$2 AND state='uncertain'")
            .bind(id).bind(self.workspace_id()).bind(HttpExchangeState::TooLarge.as_str()).bind(i32::from(status))
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct ExchangeRow {
    request_digest: String,
    state: String,
    http_status: Option<i32>,
    response_headers: Value,
    response_artifact_id: Option<Uuid>,
}

impl ExchangeRow {
    fn state(self, digest: &str) -> Result<ExchangeState, RepositoryError> {
        if self.request_digest != digest {
            return Err(denied());
        }
        Ok(
            match (HttpExchangeState::parse(&self.state), self.http_status) {
                (Some(HttpExchangeState::Completed), Some(status)) => ExchangeState::Completed {
                    status: status as u16,
                    headers: self.response_headers,
                    artifact_id: self.response_artifact_id,
                },
                (Some(HttpExchangeState::TooLarge), Some(status)) => {
                    ExchangeState::TooLarge(status as u16)
                }
                _ => ExchangeState::Uncertain,
            },
        )
    }
}

/// A recorded delivery's state; a different destination under the same key
/// is refused.
fn delivery_state(
    digest: &str,
    destination_digest: &str,
    state: &str,
    status: Option<i32>,
) -> Result<DeliveryState, RepositoryError> {
    if digest != destination_digest {
        return Err(denied());
    }
    Ok(match (HttpDeliveryState::parse(state), status) {
        (Some(HttpDeliveryState::Succeeded), Some(v)) => DeliveryState::Succeeded(v as u16),
        (Some(HttpDeliveryState::Failed), Some(v)) => DeliveryState::Failed(v as u16),
        _ => DeliveryState::Uncertain,
    })
}
