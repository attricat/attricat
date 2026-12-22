//! Approvals recorded by status transitions, and what voids them.

use super::*;

/// Approvals or retention holds a record page lists at a time.
pub const RECORD_CONTROL_PAGE_SIZE: i64 = 20;

/// One recorded approval decision.
#[derive(Debug, serde::Serialize, sqlx::FromRow, schemars::JsonSchema)]
pub struct RecordApproval {
    pub id: Uuid,
    pub attribute_code: String,
    pub context_id: Uuid,
    pub context_code: String,
    pub status: String,
    pub covers_all: bool,
    pub covered_attributes: Vec<String>,
    pub content_digest: String,
    pub approved_by_user_id: Option<Uuid>,
    pub approved_by: Option<String>,
    pub approved_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    /// `content_changed` (voided) or `superseded` by a later approval.
    pub end_reason: Option<String>,
    pub ended_by_user_id: Option<Uuid>,
    pub void_status: Option<String>,
    /// The status change that entered the approved status; `None` for
    /// approvals recorded before causes were.
    #[sqlx(skip)]
    pub cause: Option<ApprovalCause>,
}

/// The recorded status change behind an approval.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct ApprovalCause {
    /// The effective status before; `None` when the status was unset.
    pub from: Option<String>,
    /// The declared edge's code, if it has one; overrides have none.
    pub transition_code: Option<String>,
    /// `transition`, or `override` for an owner's or administrator's unlock.
    pub kind: String,
    /// `edit`, `history_restore` or `blueprint_migration`.
    pub operation: Option<String>,
    /// `person`, `api_token`, `agent`, `workflow`, `extension`,
    /// `event_handler` or `system`.
    pub channel: Option<String>,
    pub separation_waived: bool,
}

#[derive(sqlx::FromRow)]
struct RecordApprovalRow {
    #[sqlx(flatten)]
    approval: RecordApproval,
    transition_id: Option<Uuid>,
    cause_from: Option<String>,
    cause_code: Option<String>,
    cause_kind: Option<String>,
    cause_operation: Option<String>,
    cause_channel: Option<String>,
    cause_separation_waived: Option<bool>,
}

impl RecordApprovalRow {
    fn into_approval(self) -> RecordApproval {
        let cause = self
            .transition_id
            .zip(self.cause_kind)
            .map(|(_, kind)| ApprovalCause {
                from: self.cause_from,
                transition_code: self.cause_code,
                kind,
                operation: self.cause_operation,
                channel: self.cause_channel,
                separation_waived: self.cause_separation_waived.unwrap_or(false),
            });
        RecordApproval {
            cause,
            ..self.approval
        }
    }
}

/// SHA-256 of the covered effective content for the context `path`, as
/// canonical JSON with sorted keys. Absent values are omitted.
fn content_digest(
    record: &RecordValues,
    path: &[Uuid],
    coverage: &StatusCoverage,
    status_code: &str,
) -> String {
    let codes: BTreeSet<&str> = match coverage {
        StatusCoverage::All => record.attributes.keys().map(String::as_str).collect(),
        StatusCoverage::Attributes(codes) => codes.iter().map(String::as_str).collect(),
    };
    let document: Map<String, Value> = codes
        .into_iter()
        .filter(|code| coverage.covers(code, status_code))
        .filter_map(|code| Some((code.to_owned(), effective(record, path, code)?.clone())))
        .collect();
    canonical_json_sha256(&Value::Object(document)).expect("JSON value serializes")
}

impl AttricatRepository {
    /// Records an approval for every change into a status that declares one,
    /// superseding the previous decision for that status attribute and context.
    /// `transition_ids` are the changes' recorded transitions, in order.
    pub(super) async fn store_approvals(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        changes: &[StatusChange],
        transition_ids: &[Uuid],
        tree: &ContextTree,
        content: &RecordValues,
    ) -> Result<(), RepositoryError> {
        let actor = self.acting_principal();
        for (change, transition_id) in changes.iter().zip(transition_ids) {
            let Some(approval) = status_approval(&change.schema, &change.after) else {
                continue;
            };
            sqlx::query(
                "UPDATE record_approvals SET ended_at = now(), end_reason = 'superseded', ended_by_user_id = $5 WHERE workspace_id = $1 AND record_id = $2 AND attribute_code = $3 AND context_id = $4 AND ended_at IS NULL",
            )
            .bind(self.workspace_id.0)
            .bind(record.id)
            .bind(&change.attribute_code)
            .bind(change.context_id)
            .bind(actor.map(|actor| actor.user_id))
            .execute(&mut **transaction)
            .await?;
            let covered = match &approval.covers {
                StatusCoverage::All => Vec::new(),
                StatusCoverage::Attributes(codes) => codes.clone(),
            };
            let content_digest = content_digest(
                content,
                &tree.path(change.context_id, true)?,
                &approval.covers,
                &change.attribute_code,
            );
            let approval_id = Uuid::new_v4();
            if let Some(memo) = self.batch_memo() {
                memo.cache(super::NO_ACTIVE_APPROVALS_MEMO, &record.id, false);
            }
            sqlx::query(
                "INSERT INTO record_approvals (id, workspace_id, record_id, attribute_code, context_id, status, covers_all, covered_attributes, content_digest, approved_by_user_id, approved_by_token_id, transition_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
            )
            .bind(approval_id)
            .bind(self.workspace_id.0)
            .bind(record.id)
            .bind(&change.attribute_code)
            .bind(change.context_id)
            .bind(change.after.as_str())
            .bind(approval.covers == StatusCoverage::All)
            .bind(&covered)
            .bind(&content_digest)
            .bind(actor.map(|actor| actor.user_id))
            .bind(actor.and_then(|actor| actor.token_id))
            .bind(transition_id)
            .execute(&mut **transaction)
            .await?;
            self.write_control_audit_event(
                transaction,
                "record.approval.record",
                record.id,
                serde_json::json!({
                    "approval_id": approval_id,
                    "attribute_code": change.attribute_code,
                    "context_code": change.context_code,
                    "status": change.after,
                    "content_digest": content_digest,
                }),
            )
            .await?;
        }
        Ok(())
    }

    /// Ends approvals whose covered content no longer matches their digest. A
    /// context still in the approved status moves to the declared `void_to`
    /// status in the same transaction, parents before children so an
    /// inheriting context is not given a redundant local value. These system
    /// transitions bypass edge restrictions, transition conditions and
    /// guarding rules: the write's own changes were checked before them.
    pub(super) async fn void_changed_approvals(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        attributes: &[StatusAttribute],
        write: &WriteContext,
        content: &RecordValues,
    ) -> Result<(), RepositoryError> {
        let tree = &write.tree;
        struct Voided<'a> {
            depth: usize,
            attribute: &'a StatusAttribute,
            context: &'a ContextNode,
            status: String,
            void_to: String,
        }
        let approvals = sqlx::query_as::<_, (Uuid, String, Uuid, String, bool, Vec<String>, String)>(
            "SELECT id, attribute_code, context_id, status, covers_all, covered_attributes, content_digest FROM record_approvals WHERE workspace_id = $1 AND record_id = $2 AND ended_at IS NULL",
        )
        .bind(self.workspace_id.0)
        .bind(record.id)
        .fetch_all(&mut **transaction)
        .await?;
        let mut voided = Vec::new();
        for (id, attribute_code, context_id, status, covers_all, covered, approved_digest) in
            approvals
        {
            let Some(context) = tree.get(context_id) else {
                continue;
            };
            let coverage = if covers_all {
                StatusCoverage::All
            } else {
                StatusCoverage::Attributes(covered)
            };
            let path = tree.path(context_id, true)?;
            if content_digest(content, &path, &coverage, &attribute_code) == approved_digest {
                continue;
            }
            let attribute = attributes
                .iter()
                .find(|attribute| attribute.code == attribute_code);
            let void_to = attribute
                .and_then(|attribute| {
                    status_approval(&attribute.schema, &Value::String(status.clone()))
                })
                .map(|approval| approval.void_to);
            sqlx::query(
                "UPDATE record_approvals SET ended_at = now(), end_reason = 'content_changed', ended_by_user_id = $2, void_status = $3 WHERE id = $1 AND workspace_id = $4 AND ended_at IS NULL",
            )
            .bind(id)
            .bind(self.acting_principal().map(|actor| actor.user_id))
            .bind(&void_to)
            .bind(self.workspace_id.0)
            .execute(&mut **transaction)
            .await?;
            self.write_control_audit_event(
                transaction,
                "record.approval.void",
                record.id,
                serde_json::json!({
                    "approval_id": id,
                    "attribute_code": attribute_code,
                    "context_code": context.code,
                    "status": status,
                    "void_to": void_to,
                }),
            )
            .await?;
            if let (Some(attribute), Some(void_to)) = (attribute, void_to) {
                voided.push(Voided {
                    depth: tree.depth(context_id)?,
                    attribute,
                    context,
                    status,
                    void_to,
                });
            }
        }
        voided.sort_by_key(|voided| voided.depth);
        for voided in voided {
            let Voided {
                attribute,
                context,
                status,
                void_to,
                ..
            } = voided;
            // An earlier void may already have moved an inheriting context.
            let projection = write.preview(transaction, record.id).await?;
            let path = tree.path(context.id, true)?;
            let current =
                effective_projection(&projection, tree, &path, attribute.inherit, &attribute.code);
            if current.as_str() != Some(status.as_str()) {
                continue;
            }
            self.insert_value_in(
                transaction,
                write,
                record,
                NewAttributeValue::Scalar {
                    attribute_id: Some(attribute.id),
                    attribute_code: None,
                    context_id: Some(context.id),
                    value: Value::String(void_to.clone()),
                },
            )
            .await?;
            self.record_status_transition(
                transaction,
                record,
                &StatusChange {
                    attribute_code: attribute.code.clone(),
                    schema: Value::Null,
                    context_id: context.id,
                    context_code: context.code.clone(),
                    before: Value::String(status),
                    after: Value::String(void_to),
                },
                None,
                TransitionKind::ApprovalVoid,
                false,
                false,
            )
            .await?;
        }
        Ok(())
    }

    /// Up to `limit` approval decisions recorded on a record, newest first,
    /// continuing before the `(approved_at, id)` of the last one seen.
    pub async fn record_approvals(
        &self,
        record_id: Uuid,
        before: Option<(DateTime<Utc>, Uuid)>,
        limit: i64,
    ) -> Result<Vec<RecordApproval>, RepositoryError> {
        self.approval_rows(record_id, before, None, limit).await
    }

    /// A page of at least [`RECORD_CONTROL_PAGE_SIZE`] approvals, newest
    /// first, and whether more follow. A page never ends inside one
    /// `approved_at`: approvals one write recorded in several contexts share
    /// it, and stay together.
    pub async fn record_approval_page(
        &self,
        record_id: Uuid,
        before: Option<(DateTime<Utc>, Uuid)>,
    ) -> Result<(Vec<RecordApproval>, bool), RepositoryError> {
        let mut items = self
            .approval_rows(record_id, before, None, RECORD_CONTROL_PAGE_SIZE + 1)
            .await?;
        if items.len() <= RECORD_CONTROL_PAGE_SIZE as usize {
            return Ok((items, false));
        }
        items.truncate(RECORD_CONTROL_PAGE_SIZE as usize);
        let last = items.last().expect("a full page has a last item");
        let cursor = (last.approved_at, last.id);
        let rest = self
            .approval_rows(record_id, Some(cursor), Some(cursor.0), i64::MAX)
            .await?;
        items.extend(rest);
        let last = items.last().expect("a full page has a last item");
        let has_more = !self
            .approval_rows(record_id, Some((last.approved_at, last.id)), None, 1)
            .await?
            .is_empty();
        Ok((items, has_more))
    }

    /// Approvals before `before`, newest first, recorded at `at` when given.
    async fn approval_rows(
        &self,
        record_id: Uuid,
        before: Option<(DateTime<Utc>, Uuid)>,
        at: Option<DateTime<Utc>>,
        limit: i64,
    ) -> Result<Vec<RecordApproval>, RepositoryError> {
        let (time, id) = before.map_or((None, None), |(time, id)| (Some(time), Some(id)));
        Ok(sqlx::query_as::<_, RecordApprovalRow>(
            "SELECT a.id, a.attribute_code, a.context_id, c.code AS context_code, a.status, a.covers_all, a.covered_attributes, a.content_digest, a.approved_by_user_id, COALESCE(u.display_name, u.email) AS approved_by, a.approved_at, a.ended_at, a.end_reason, a.ended_by_user_id, a.void_status, a.transition_id, t.from_status AS cause_from, t.edge_code AS cause_code, t.kind AS cause_kind, t.operation AS cause_operation, t.channel AS cause_channel, t.separation_waived AS cause_separation_waived FROM record_approvals a JOIN attribute_contexts c ON c.id = a.context_id LEFT JOIN users u ON u.id = a.approved_by_user_id LEFT JOIN record_status_transitions t ON t.id = a.transition_id AND t.workspace_id = a.workspace_id WHERE a.workspace_id = $1 AND a.record_id = $2 AND ($3::timestamptz IS NULL OR (a.approved_at, a.id) < ($3, $4::uuid)) AND ($6::timestamptz IS NULL OR a.approved_at = $6) ORDER BY a.approved_at DESC, a.id DESC LIMIT $5",
        )
        .bind(self.workspace_id.0)
        .bind(record_id)
        .bind(time)
        .bind(id)
        .bind(limit)
        .bind(at)
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(RecordApprovalRow::into_approval)
        .collect())
    }
}
