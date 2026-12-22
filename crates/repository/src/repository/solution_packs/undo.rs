//! Undoing an applied solution pack: what that would remove, and removing it.
//!
//! An undo deletes what applying the pack created, with every record of its
//! blueprints, in one transaction. It never touches what the workspace made
//! itself: anything outside the pack that uses it blocks the undo. Extensions
//! stay installed, since they may hold data and serve more than this pack.
//!
//! The person confirms one exact preview through its fingerprint, so nothing
//! added after they looked is deleted unseen. Deleting the rows, rather than
//! marking them deleted, lets the same pack be installed again.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::{
    domain_events::{CONTEXT_DELETED_V1, RECORD_DELETED_V1},
    model::{AttributeContext, Record},
    persistence_rows::{Db, IntoDomain},
    repository::{
        contexts::context_event,
        generations::{Generation, advance_generation},
        record_commands::lock_record_writes,
    },
};

/// The most records one undo deletes. A workspace with more has been put to
/// use, and one transaction should not grow without a bound.
const MAX_UNDO_RECORDS: usize = 10_000;

/// How many names a blocker lists; its count covers all of them.
const MAX_BLOCKER_ITEMS: usize = 10;

/// The audit metadata key under which an undo records its preview.
const UNDO_AUDIT_KEY: &str = "solution_pack_undo";

attricat_domain::code_enum! {
    /// Why a pack cannot be undone yet.
    pub enum SolutionPackUndoBlockerKind (UnknownSolutionPackUndoBlockerKind: "solution pack undo blocker") {
        /// Another applied pack builds on this one.
        SolutionPacks => "solution_packs",
        /// Blueprints of the workspace use the pack's definitions.
        Blueprints => "blueprints",
        Rules => "rules",
        Workflows => "workflows",
        /// Contexts of the workspace inherit from the pack's.
        Contexts => "contexts",
        /// Records outside the pack link to its records, or hold values in
        /// its contexts.
        LinkedRecords => "linked_records",
        /// A file retention hold protects one of the pack's records.
        RetentionHolds => "retention_holds",
        /// More records than one undo may delete.
        TooManyRecords => "too_many_records",
    }
}

/// An application an undo removes, or leaves because others need it.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct SolutionPackUndoPack {
    pub application_id: Uuid,
    pub pack_id: String,
    pub name: String,
    pub version: String,
}

/// A definition the undo deletes.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct SolutionPackUndoResource {
    pub kind: PlanResourceKind,
    pub code: String,
    /// Whether the workspace revised it after the pack created it.
    pub changed: bool,
}

#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct SolutionPackUndoBlocker {
    pub kind: SolutionPackUndoBlockerKind,
    pub count: usize,
    /// The first few, by code or name; none for records.
    pub items: Vec<String>,
}

/// Records the undo deletes with the pack's blueprints.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct SolutionPackUndoRecords {
    /// Sample records as the pack created them.
    pub sample: usize,
    /// Records people or integrations added, and sample records they changed.
    pub added_or_changed: usize,
}

/// What undoing a pack would remove.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct SolutionPackUndoPreview {
    /// The packs to remove, in the order they go.
    pub packs: Vec<SolutionPackUndoPack>,
    /// Prerequisites installed with the pack that stay, because another
    /// applied pack needs them.
    pub kept_packs: Vec<SolutionPackUndoPack>,
    pub resources: Vec<SolutionPackUndoResource>,
    pub records: SolutionPackUndoRecords,
    /// Extensions the packs brought, which stay installed.
    pub kept_extensions: Vec<String>,
    pub blockers: Vec<SolutionPackUndoBlocker>,
    /// Identifies this exact preview when confirming it.
    pub fingerprint: String,
}

#[derive(sqlx::FromRow)]
struct UndoApplication {
    id: Uuid,
    plan_id: Uuid,
    pack_id: String,
    pack_version: String,
    pack_name: String,
    state: String,
    finished_at: DateTime<Utc>,
}

impl UndoApplication {
    fn summary(&self) -> SolutionPackUndoPack {
        SolutionPackUndoPack {
            application_id: self.id,
            pack_id: self.pack_id.clone(),
            name: self.pack_name.clone(),
            version: self.pack_version.clone(),
        }
    }
}

#[derive(sqlx::FromRow)]
struct UndoStep {
    resource_kind: String,
    target_id: Uuid,
    target_code: String,
    action: String,
    normalized_payload: Option<Value>,
}

/// Everything the undo works on, read under its locks.
struct UndoScope {
    applications: Vec<UndoApplication>,
    /// The targets applying the packs created, by kind.
    created: BTreeMap<PlanResourceKind, Vec<(Uuid, String)>>,
    /// Extension layout entries the packs appended.
    layout: Vec<ExtensionLayoutPayloadEntry>,
    /// Explore sections the packs declared.
    sections: Vec<String>,
    /// Every record row of the packs' blueprints, deleted ones included.
    records: Vec<Uuid>,
}

impl UndoScope {
    fn ids(&self, kind: PlanResourceKind) -> Vec<Uuid> {
        self.created
            .get(&kind)
            .into_iter()
            .flatten()
            .map(|(id, _)| *id)
            .collect()
    }

    fn codes(&self, kind: PlanResourceKind) -> Vec<String> {
        self.created
            .get(&kind)
            .into_iter()
            .flatten()
            .map(|(_, code)| code.clone())
            .collect()
    }

    /// A PostgreSQL pattern matching a definition that names anything the
    /// undo deletes, by code or ID; none when nothing it deletes has a name.
    fn reference_pattern(&self) -> Option<String> {
        let names: Vec<String> = [
            PlanResourceKind::Blueprint,
            PlanResourceKind::Context,
            PlanResourceKind::Rule,
            PlanResourceKind::Workflow,
        ]
        .into_iter()
        .flat_map(|kind| self.codes(kind))
        .chain(
            self.ids(PlanResourceKind::PresentationAsset)
                .into_iter()
                .map(|id| id.to_string()),
        )
        .filter(|name| {
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        })
        .collect();
        // A code is never part of a longer, hyphenated or dotted one.
        (!names.is_empty())
            .then(|| format!("(^|[^A-Za-z0-9_-])({})($|[^A-Za-z0-9_-])", names.join("|")))
    }
}

impl AttricatRepository {
    /// What undoing an application would remove and what stands in the way.
    /// With `include_prerequisites`, that covers the packs installed along
    /// with it that nothing else needs.
    pub async fn preview_solution_pack_undo(
        &self,
        application_id: Uuid,
        include_prerequisites: bool,
    ) -> Result<SolutionPackUndoPreview, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let (preview, _) = self
            .solution_pack_undo(&mut tx, application_id, include_prerequisites)
            .await?;
        // Nothing was written; this only releases the snapshot.
        tx.rollback().await?;
        Ok(preview)
    }

    /// Removes what [`Self::preview_solution_pack_undo`] reported, or fails
    /// without changing anything when the workspace no longer matches
    /// `fingerprint`.
    pub async fn undo_solution_pack(
        &self,
        application_id: Uuid,
        include_prerequisites: bool,
        fingerprint: &str,
    ) -> Result<SolutionPackUndoPreview, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let mut tx = self.pool.begin().await?;
        set_solution_pack_transaction_timeouts(&mut tx).await?;
        self.lock_for_undo(&mut tx, application_id).await?;
        let (preview, scope) = self
            .solution_pack_undo(&mut tx, application_id, include_prerequisites)
            .await?;
        if preview.fingerprint != fingerprint {
            return Err(RepositoryError::SolutionPackUndoChanged);
        }
        if !preview.blockers.is_empty() {
            return Err(RepositoryError::SolutionPackUndoBlocked(
                preview
                    .blockers
                    .iter()
                    .map(|blocker| blocker.kind.as_str().to_owned())
                    .collect(),
            ));
        }
        self.remove_records(&mut tx, &scope).await?;
        self.remove_automation(&mut tx, &scope).await?;
        self.remove_contexts(&mut tx, &scope).await?;
        self.remove_blueprints(&mut tx, &scope).await?;
        self.remove_presentation(&mut tx, &scope).await?;
        self.remove_workspace_settings(&mut tx, &scope).await?;
        self.settle_undone_applications(&mut tx, &scope).await?;
        for generation in [
            Generation::Attricat,
            Generation::Contexts,
            Generation::Extensions,
            Generation::Access,
        ] {
            advance_generation(&mut tx, workspace_id, generation).await?;
        }
        // The same pack applied again gets IDs the deleted rows never had, so
        // nothing cached or remembered under the old ones can resurface.
        sqlx::query("UPDATE workspaces SET catalog_epoch = catalog_epoch + 1, updated_at = now() WHERE id = $1")
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?;
        let metadata = serde_json::to_value(&preview).expect("undo preview serializes");
        self.commit_mutation_with_audit_metadata(tx, UNDO_AUDIT_KEY, metadata)
            .await?;
        Ok(preview)
    }

    /// Holds off everything that could add to what is being removed: pack
    /// applications, catalog changes and record writes, in the lock order of
    /// `mod.rs`.
    async fn lock_for_undo(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        application_id: Uuid,
    ) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        // An apply step holds its application before the workspace.
        sqlx::query("SELECT id FROM solution_pack_applications WHERE workspace_id=$1 AND (id=$2 OR plan_id IN (SELECT plan_id FROM solution_pack_install_packs WHERE workspace_id=$1)) ORDER BY id FOR UPDATE")
            .bind(workspace_id)
            .bind(application_id)
            .execute(&mut **tx)
            .await?;
        sqlx::query("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
            .bind(workspace_id)
            .execute(&mut **tx)
            .await?;
        self.lock_relationship_cardinality_writes(tx).await?;
        lock_record_writes(tx, workspace_id, true).await
    }

    async fn solution_pack_undo(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        application_id: Uuid,
        include_prerequisites: bool,
    ) -> Result<(SolutionPackUndoPreview, UndoScope), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let installing: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM solution_pack_installs WHERE workspace_id=$1 AND state IN ('queued','running'))")
            .bind(workspace_id)
            .fetch_one(&mut **tx)
            .await?;
        if installing {
            return Err(RepositoryError::SolutionPackInstallActive);
        }
        let (applications, kept) = self
            .undo_applications(tx, application_id, include_prerequisites)
            .await?;
        let scope = self.undo_scope(tx, applications).await?;
        let blockers = self.undo_blockers(tx, &scope).await?;
        let plan_ids: Vec<Uuid> = scope.applications.iter().map(|a| a.plan_id).collect();
        let kept_extensions = sqlx::query_scalar("SELECT DISTINCT r.extension_id FROM solution_pack_plan_extension_releases r JOIN extension_installations i ON i.workspace_id=r.workspace_id AND i.extension_id=r.extension_id WHERE r.workspace_id=$1 AND r.plan_id=ANY($2) ORDER BY 1")
            .bind(workspace_id)
            .bind(&plan_ids)
            .fetch_all(&mut **tx)
            .await?;
        let mut preview = SolutionPackUndoPreview {
            packs: scope
                .applications
                .iter()
                .map(UndoApplication::summary)
                .collect(),
            kept_packs: kept.iter().map(UndoApplication::summary).collect(),
            resources: self.undo_resources(tx, &scope).await?,
            records: self.undo_records(tx, &scope).await?,
            kept_extensions,
            blockers,
            fingerprint: String::new(),
        };
        preview.fingerprint = self.undo_fingerprint(tx, &preview, &scope).await?;
        Ok((preview, scope))
    }

    /// Covers the preview and the state of every record it counts, so one
    /// edit to a record already counted as changed is noticed as well.
    async fn undo_fingerprint(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        preview: &SolutionPackUndoPreview,
        scope: &UndoScope,
    ) -> Result<String, RepositoryError> {
        let records: String = sqlx::query_scalar("SELECT md5(COALESCE(string_agg(id::text || updated_at::text || COALESCE(deleted_at::text, ''), ',' ORDER BY id), '')) FROM records WHERE workspace_id=$1 AND id=ANY($2)")
            .bind(self.workspace_id.0)
            .bind(&scope.records)
            .fetch_one(&mut **tx)
            .await?;
        json_sha256(&serde_json::json!({ "preview": preview, "records": records }))
    }

    /// The applications to remove, dependents first, and the prerequisites
    /// installed with them that others still need.
    async fn undo_applications(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        application_id: Uuid,
        include_prerequisites: bool,
    ) -> Result<(Vec<UndoApplication>, Vec<UndoApplication>), RepositoryError> {
        const COLUMNS: &str = "a.id,a.plan_id,a.pack_id,a.pack_version,a.state,COALESCE(a.completed_at,a.updated_at) AS finished_at,(SELECT p.pack_name FROM solution_pack_plans p WHERE p.id=a.plan_id) AS pack_name";
        let workspace_id = self.workspace_id.0;
        let root = sqlx::query_as::<_, UndoApplication>(AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM solution_pack_applications a WHERE a.workspace_id=$1 AND a.id=$2"
        )))
        .bind(workspace_id)
        .bind(application_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(RepositoryError::NotFound("solution-pack application"))?;
        if stored_code::<SolutionPackApplicationState>(root.state.clone())?
            == SolutionPackApplicationState::Undone
        {
            return Err(RepositoryError::SolutionPackAlreadyUndone);
        }
        let candidates = if include_prerequisites {
            // Later packs of an install need the earlier ones.
            sqlx::query_as::<_, UndoApplication>(AssertSqlSafe(format!(
                "SELECT {COLUMNS} FROM solution_pack_install_packs root \
                 JOIN solution_pack_install_packs earlier ON earlier.workspace_id=root.workspace_id AND earlier.install_id=root.install_id AND earlier.position<root.position \
                 JOIN solution_pack_applications a ON a.workspace_id=earlier.workspace_id AND a.plan_id=earlier.plan_id \
                 WHERE root.workspace_id=$1 AND root.plan_id=$2 AND a.state<>'undone' ORDER BY earlier.position DESC"
            )))
            .bind(workspace_id)
            .bind(root.plan_id)
            .fetch_all(&mut **tx)
            .await?
        } else {
            Vec::new()
        };
        let mut removed = vec![root];
        let mut kept = Vec::new();
        for candidate in candidates {
            let going: Vec<Uuid> = removed.iter().map(|application| application.id).collect();
            if self
                .dependent_packs(tx, &[candidate.id], &going)
                .await?
                .is_empty()
            {
                removed.push(candidate);
            } else {
                kept.push(candidate);
            }
        }
        Ok((removed, kept))
    }

    /// IDs of applied packs outside `going` that build on anything in
    /// `targets`, which are applications or resources.
    async fn dependent_packs(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        targets: &[Uuid],
        going: &[Uuid],
    ) -> Result<Vec<String>, RepositoryError> {
        Ok(sqlx::query_scalar("SELECT DISTINCT a.pack_id FROM solution_pack_applications a JOIN solution_pack_application_steps s ON s.workspace_id=a.workspace_id AND s.application_id=a.id WHERE a.workspace_id=$1 AND s.target_id=ANY($2) AND a.id<>ALL($3) AND a.state IN ('running','completed','failed') ORDER BY a.pack_id")
            .bind(self.workspace_id.0)
            .bind(targets)
            .bind(going)
            .fetch_all(&mut **tx)
            .await?)
    }

    async fn undo_scope(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        applications: Vec<UndoApplication>,
    ) -> Result<UndoScope, RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let ids: Vec<Uuid> = applications.iter().map(|a| a.id).collect();
        let steps = sqlx::query_as::<_, UndoStep>("SELECT s.resource_kind,s.target_id,s.target_code,a.action,a.normalized_payload FROM solution_pack_application_steps s JOIN solution_pack_plan_actions a ON a.workspace_id=s.workspace_id AND a.plan_id=s.plan_id AND a.position=s.position WHERE s.workspace_id=$1 AND s.application_id=ANY($2) AND s.state='completed' ORDER BY s.application_id,s.position")
            .bind(workspace_id)
            .bind(&ids)
            .fetch_all(&mut **tx)
            .await?;
        let mut scope = UndoScope {
            applications,
            created: BTreeMap::new(),
            layout: Vec::new(),
            sections: Vec::new(),
            records: Vec::new(),
        };
        for step in steps {
            let kind: PlanResourceKind = stored_code(step.resource_kind)?;
            let action: PlanActionKind = stored_code(step.action)?;
            match (kind, action) {
                (PlanResourceKind::WorkspaceSetting, PlanActionKind::Append) => {
                    let Some(payload) = step.normalized_payload else {
                        continue;
                    };
                    if step.target_code == EXTENSION_LAYOUT_TARGET {
                        scope
                            .layout
                            .extend(parse_extension_layout_payload(payload)?);
                    } else if step.target_code == EXPLORE_NAVIGATION_TARGET {
                        scope
                            .sections
                            .extend(parse_explore_navigation_payload(payload)?.sections);
                    }
                }
                (_, PlanActionKind::Create) => scope
                    .created
                    .entry(kind)
                    .or_default()
                    .push((step.target_id, step.target_code)),
                _ => {}
            }
        }
        scope.records = sqlx::query_scalar("SELECT id FROM records WHERE workspace_id=$1 AND blueprint_id=ANY($2) UNION SELECT id FROM records WHERE workspace_id=$1 AND id=ANY($3) ORDER BY 1 LIMIT $4")
            .bind(workspace_id)
            .bind(scope.ids(PlanResourceKind::Blueprint))
            .bind(scope.ids(PlanResourceKind::SampleRecord))
            .bind(i64::try_from(MAX_UNDO_RECORDS + 1).expect("the record limit fits"))
            .fetch_all(&mut **tx)
            .await?;
        Ok(scope)
    }

    async fn undo_resources(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        scope: &UndoScope,
    ) -> Result<Vec<SolutionPackUndoResource>, RepositoryError> {
        let mut changed = BTreeSet::new();
        for (kind, table) in [
            (PlanResourceKind::Blueprint, "blueprints"),
            (PlanResourceKind::Rule, "rules"),
            (PlanResourceKind::Workflow, "workflows"),
        ] {
            // Packs create the first version; each later one is an edit.
            let ids: Vec<Uuid> = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT DISTINCT id FROM {table} WHERE workspace_id=$1 AND id=ANY($2) AND version>1"
            )))
            .bind(self.workspace_id.0)
            .bind(scope.ids(kind))
            .fetch_all(&mut **tx)
            .await?;
            changed.extend(ids);
        }
        Ok(scope
            .created
            .iter()
            .filter(|(kind, _)| **kind != PlanResourceKind::SampleRecord)
            .flat_map(|(kind, targets)| targets.iter().map(move |target| (*kind, target)))
            .map(|(kind, (id, code))| SolutionPackUndoResource {
                kind,
                code: code.clone(),
                changed: changed.contains(id),
            })
            .collect())
    }

    async fn undo_records(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        scope: &UndoScope,
    ) -> Result<SolutionPackUndoRecords, RepositoryError> {
        let finished_at = scope
            .applications
            .iter()
            .map(|application| application.finished_at)
            .max()
            .expect("an undo covers at least one application");
        let (sample, added_or_changed): (i64, i64) = sqlx::query_as("SELECT count(*) FILTER (WHERE id=ANY($3) AND updated_at<=$4), count(*) FILTER (WHERE NOT (id=ANY($3) AND updated_at<=$4)) FROM records WHERE workspace_id=$1 AND id=ANY($2) AND deleted_at IS NULL")
            .bind(self.workspace_id.0)
            .bind(&scope.records)
            .bind(scope.ids(PlanResourceKind::SampleRecord))
            .bind(finished_at)
            .fetch_one(&mut **tx)
            .await?;
        Ok(SolutionPackUndoRecords {
            sample: usize::try_from(sample).unwrap_or_default(),
            added_or_changed: usize::try_from(added_or_changed).unwrap_or_default(),
        })
    }

    async fn undo_blockers(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        scope: &UndoScope,
    ) -> Result<Vec<SolutionPackUndoBlocker>, RepositoryError> {
        use SolutionPackUndoBlockerKind as Kind;
        let workspace_id = self.workspace_id.0;
        let blueprints = scope.ids(PlanResourceKind::Blueprint);
        let contexts = scope.ids(PlanResourceKind::Context);
        let mut found: Vec<(Kind, Vec<String>)> = Vec::new();

        let going: Vec<Uuid> = scope.applications.iter().map(|a| a.id).collect();
        let targets: Vec<Uuid> = going
            .iter()
            .copied()
            .chain(scope.created.values().flatten().map(|(id, _)| *id))
            .collect();
        found.push((
            Kind::SolutionPacks,
            self.dependent_packs(tx, &targets, &going).await?,
        ));

        let pattern = scope.reference_pattern();
        // Only revisions still in effect count: the latest, the published one
        // and those records use. A superseded one cannot be edited away.
        found.push((
            Kind::Blueprints,
            sqlx::query_scalar("SELECT DISTINCT b.code FROM blueprints b WHERE b.workspace_id=$1 AND b.deleted_at IS NULL AND b.id<>ALL($2) AND b.definition ~ $3 AND (b.version=(SELECT max(l.version) FROM blueprints l WHERE l.workspace_id=$1 AND l.id=b.id AND l.deleted_at IS NULL) OR b.version=(SELECT max(l.version) FROM blueprints l WHERE l.workspace_id=$1 AND l.id=b.id AND l.deleted_at IS NULL AND l.status='published') OR EXISTS(SELECT 1 FROM records r WHERE r.workspace_id=$1 AND r.blueprint_id=b.id AND r.blueprint_version=b.version AND r.deleted_at IS NULL)) ORDER BY 1")
                .bind(workspace_id)
                .bind(&blueprints)
                .bind(&pattern)
                .fetch_all(&mut **tx)
                .await?,
        ));
        found.push((
            Kind::Rules,
            sqlx::query_scalar("SELECT DISTINCT r.code FROM rules r WHERE r.workspace_id=$1 AND r.id<>ALL($2) AND (r.blueprint_id=ANY($3) OR r.context_id=ANY($4) OR (r.definition ~ $5 AND r.version=(SELECT max(l.version) FROM rules l WHERE l.workspace_id=$1 AND l.id=r.id))) ORDER BY 1")
                .bind(workspace_id)
                .bind(scope.ids(PlanResourceKind::Rule))
                .bind(&blueprints)
                .bind(&contexts)
                .bind(&pattern)
                .fetch_all(&mut **tx)
                .await?,
        ));
        found.push((
            Kind::Workflows,
            sqlx::query_scalar("SELECT DISTINCT w.code FROM workflows w WHERE w.workspace_id=$1 AND w.id<>ALL($2) AND w.definition ~ $3 AND (w.version=(SELECT max(l.version) FROM workflows l WHERE l.workspace_id=$1 AND l.id=w.id) OR EXISTS(SELECT 1 FROM workflow_lifecycles c WHERE c.workspace_id=$1 AND c.workflow_id=w.id AND c.enabled_version=w.version)) ORDER BY 1")
                .bind(workspace_id)
                .bind(scope.ids(PlanResourceKind::Workflow))
                .bind(&pattern)
                .fetch_all(&mut **tx)
                .await?,
        ));
        found.push((
            Kind::Contexts,
            sqlx::query_scalar("SELECT c.code FROM attribute_contexts c LEFT JOIN publication_channels p ON p.workspace_id=c.workspace_id AND p.context_id=c.id WHERE c.workspace_id=$1 AND c.id<>ALL($2) AND c.id<>ALL($3) AND (c.parent_id=ANY($2) OR p.required_rule_codes && $4) ORDER BY 1")
                .bind(workspace_id)
                .bind(&contexts)
                .bind(scope.ids(PlanResourceKind::PublicationChannel))
                .bind(scope.codes(PlanResourceKind::Rule))
                .fetch_all(&mut **tx)
                .await?,
        ));
        let mut blockers: Vec<SolutionPackUndoBlocker> = found
            .into_iter()
            .filter(|(_, items)| !items.is_empty())
            .map(|(kind, mut items)| {
                let count = items.len();
                items.truncate(MAX_BLOCKER_ITEMS);
                SolutionPackUndoBlocker { kind, count, items }
            })
            .collect();

        let linked: i64 = sqlx::query_scalar("SELECT count(*) FROM (SELECT v.record_id FROM attribute_values v JOIN records r ON r.workspace_id=v.workspace_id AND r.id=v.record_id WHERE v.workspace_id=$1 AND r.deleted_at IS NULL AND v.record_id<>ALL($2) AND (v.relationship_target_record_id=ANY($2) OR v.context_id=ANY($3)) UNION SELECT m.target_record_id FROM record_movement_applications m WHERE m.workspace_id=$1 AND m.record_id=ANY($2) AND m.target_record_id<>ALL($2) UNION SELECT m.record_id FROM record_movement_applications m WHERE m.workspace_id=$1 AND m.target_record_id=ANY($2) AND m.record_id<>ALL($2)) linked")
            .bind(workspace_id)
            .bind(&scope.records)
            .bind(&contexts)
            .fetch_one(&mut **tx)
            .await?;
        let held: i64 = sqlx::query_scalar("SELECT count(*) FROM file_retention_holds WHERE workspace_id=$1 AND record_id=ANY($2) AND released_at IS NULL AND held_until>now()")
            .bind(workspace_id)
            .bind(&scope.records)
            .fetch_one(&mut **tx)
            .await?;
        let too_many = if scope.records.len() > MAX_UNDO_RECORDS {
            scope.records.len()
        } else {
            0
        };
        for (kind, count) in [
            (
                Kind::LinkedRecords,
                usize::try_from(linked).unwrap_or_default(),
            ),
            (
                Kind::RetentionHolds,
                usize::try_from(held).unwrap_or_default(),
            ),
            (Kind::TooManyRecords, too_many),
        ] {
            if count > 0 {
                blockers.push(SolutionPackUndoBlocker {
                    kind,
                    count,
                    items: Vec::new(),
                });
            }
        }
        Ok(blockers)
    }

    /// Deletes the packs' records and everything kept about them. Audit
    /// entries stay, without the values they recorded.
    async fn remove_records(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        scope: &UndoScope,
    ) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let live = sqlx::query_as::<_, Db<Record>>("SELECT id, blueprint_id, blueprint_version, projections, system_tags, system_metadata, ('attricat.sample'=ANY(system_tags)) AS is_sample, created_at, updated_at, deleted_at FROM records WHERE workspace_id=$1 AND id=ANY($2) AND deleted_at IS NULL ORDER BY id")
            .bind(workspace_id)
            .bind(&scope.records)
            .fetch_all(&mut **tx)
            .await?
            .into_domain();
        let events = live
            .iter()
            .map(|record| {
                self.record_mutation_event(
                    RECORD_DELETED_V1,
                    record,
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                )
            })
            .collect();
        self.enqueue_events(tx, events).await?;
        for statement in [
            "UPDATE conversations SET record_id=NULL,context_id=NULL,auto_approve_user_id=NULL,auto_approve_enabled_at=NULL,updated_at=now() WHERE workspace_id=$1 AND record_id=ANY($2)",
            "DELETE FROM tasks WHERE workspace_id=$1 AND kind='rule_run.v1' AND subject_id IN (SELECT id FROM rule_runs WHERE workspace_id=$1 AND scope_record_id=ANY($2))",
            "DELETE FROM rule_findings WHERE workspace_id=$1 AND record_id=ANY($2)",
            "DELETE FROM rule_runs WHERE workspace_id=$1 AND scope_record_id=ANY($2)",
            "DELETE FROM file_retention_holds WHERE workspace_id=$1 AND record_id=ANY($2)",
            "DELETE FROM extension_handler_attempts WHERE workspace_id=$1 AND record_id=ANY($2)",
            "DELETE FROM extension_operation_run_records WHERE workspace_id=$1 AND record_id=ANY($2)",
            "DELETE FROM user_notifications WHERE workspace_id=$1 AND subject_id=ANY($2)",
            "DELETE FROM record_movement_applications WHERE workspace_id=$1 AND (record_id=ANY($2) OR target_record_id=ANY($2))",
            "DELETE FROM record_extension_annotation_revisions WHERE workspace_id=$1 AND record_id=ANY($2)",
            "DELETE FROM record_comments WHERE workspace_id=$1 AND record_id=ANY($2)",
            "DELETE FROM record_channel_publications WHERE workspace_id=$1 AND record_id=ANY($2)",
            "DELETE FROM record_approvals WHERE workspace_id=$1 AND record_id=ANY($2)",
            "DELETE FROM record_status_transitions WHERE workspace_id=$1 AND record_id=ANY($2)",
            "DELETE FROM record_unique_key_values WHERE workspace_id=$1 AND record_id=ANY($2)",
            "DELETE FROM record_reusable_attribute_attachments WHERE workspace_id=$1 AND record_id=ANY($2)",
            "DELETE FROM record_blueprint_migrations WHERE workspace_id=$1 AND record_id=ANY($2)",
            "DELETE FROM attribute_value_history WHERE workspace_id=$1 AND (record_id=ANY($2) OR relationship_target_record_id=ANY($2))",
            // Outside records that still link here are deleted ones; a live
            // one would have blocked the undo.
            "DELETE FROM attribute_values WHERE workspace_id=$1 AND (record_id=ANY($2) OR relationship_target_record_id=ANY($2))",
            "DELETE FROM audit_event_changes c USING attributes a WHERE a.workspace_id=$1 AND a.record_id=ANY($2) AND c.workspace_id=$1 AND c.attribute_id=a.id",
            "DELETE FROM attributes WHERE workspace_id=$1 AND record_id=ANY($2)",
            "DELETE FROM records WHERE workspace_id=$1 AND id=ANY($2)",
        ] {
            sqlx::query(statement)
                .bind(workspace_id)
                .bind(&scope.records)
                .execute(&mut **tx)
                .await?;
        }
        Ok(())
    }

    async fn remove_automation(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        scope: &UndoScope,
    ) -> Result<(), RepositoryError> {
        for (kind, statements) in [
            (
                PlanResourceKind::Rule,
                &[
                    "DELETE FROM tasks WHERE workspace_id=$1 AND kind='rule_run.v1' AND subject_id IN (SELECT id FROM rule_runs WHERE workspace_id=$1 AND rule_id=ANY($2))",
                    "DELETE FROM rule_findings WHERE workspace_id=$1 AND rule_id=ANY($2)",
                    "DELETE FROM rule_runs WHERE workspace_id=$1 AND rule_id=ANY($2)",
                    "DELETE FROM rule_schedule_states WHERE workspace_id=$1 AND rule_id=ANY($2)",
                    "DELETE FROM rule_lifecycles WHERE workspace_id=$1 AND rule_id=ANY($2)",
                    "DELETE FROM rules WHERE workspace_id=$1 AND id=ANY($2)",
                ][..],
            ),
            (
                PlanResourceKind::Workflow,
                &[
                    "DELETE FROM tasks WHERE workspace_id=$1 AND kind='workflow_run.v1' AND subject_id IN (SELECT id FROM workflow_runs WHERE workspace_id=$1 AND workflow_id=ANY($2))",
                    "DELETE FROM workflow_runs WHERE workspace_id=$1 AND workflow_id=ANY($2)",
                    "DELETE FROM workflow_schedule_states WHERE workspace_id=$1 AND workflow_id=ANY($2)",
                    "DELETE FROM workflow_lifecycles WHERE workspace_id=$1 AND workflow_id=ANY($2)",
                    "DELETE FROM workflows WHERE workspace_id=$1 AND id=ANY($2)",
                ][..],
            ),
            (
                PlanResourceKind::SavedSearch,
                &["DELETE FROM saved_views WHERE workspace_id=$1 AND id=ANY($2)"][..],
            ),
        ] {
            self.delete_by_ids(tx, statements, &scope.ids(kind)).await?;
        }
        Ok(())
    }

    /// Deletes the packs' contexts, children first, and the publication
    /// channels they added to contexts that stay.
    async fn remove_contexts(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        scope: &UndoScope,
    ) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let mut contexts = scope.ids(PlanResourceKind::Context);
        let mut channels = scope.ids(PlanResourceKind::PublicationChannel);
        channels.extend(&contexts);
        channels.sort_unstable();
        channels.dedup();
        for context_id in &channels {
            // Consumers learn that records outside the pack are withdrawn.
            self.clear_context_publications(tx, *context_id).await?;
        }
        self.delete_by_ids(
            tx,
            &[
                "DELETE FROM record_channel_publications WHERE workspace_id=$1 AND context_id=ANY($2)",
                "DELETE FROM publication_channels WHERE workspace_id=$1 AND context_id=ANY($2)",
            ],
            &channels,
        )
        .await?;
        let deleted = sqlx::query_as::<_, Db<AttributeContext>>(
            "SELECT id, code, data, parent_id FROM attribute_contexts WHERE workspace_id=$1 AND id=ANY($2)",
        )
        .bind(workspace_id)
        .bind(&contexts)
        .fetch_all(&mut **tx)
        .await?
        .into_domain();
        self.delete_by_ids(
            tx,
            &[
                "UPDATE conversations SET context_id=NULL,updated_at=now() WHERE workspace_id=$1 AND context_id=ANY($2)",
                // The entry keeps the context's code.
                "UPDATE audit_event_changes SET context_id=NULL WHERE workspace_id=$1 AND context_id=ANY($2)",
                "DELETE FROM attribute_value_history WHERE workspace_id=$1 AND context_id=ANY($2)",
                "DELETE FROM attribute_values WHERE workspace_id=$1 AND context_id=ANY($2)",
                "DELETE FROM rule_findings WHERE workspace_id=$1 AND context_id=ANY($2)",
                "UPDATE extension_operation_runs SET connector_job_id=NULL WHERE workspace_id=$1 AND connector_job_id IN (SELECT id FROM blueprint_connector_jobs WHERE workspace_id=$1 AND context_id=ANY($2))",
                "DELETE FROM blueprint_connector_jobs WHERE workspace_id=$1 AND context_id=ANY($2)",
            ],
            &contexts,
        )
        .await?;
        // A context goes once none of the others inherits from it.
        while !contexts.is_empty() {
            let leaves: Vec<Uuid> = sqlx::query_scalar("DELETE FROM attribute_contexts c WHERE c.workspace_id=$1 AND c.id=ANY($2) AND NOT EXISTS (SELECT 1 FROM attribute_contexts child WHERE child.workspace_id=$1 AND child.parent_id=c.id) RETURNING c.id")
                .bind(workspace_id)
                .bind(&contexts)
                .fetch_all(&mut **tx)
                .await?;
            if leaves.is_empty() {
                // The rest was deleted by hand before the undo.
                break;
            }
            contexts.retain(|id| !leaves.contains(id));
        }
        for context in &deleted {
            self.enqueue_event(tx, context_event(self, CONTEXT_DELETED_V1, context))
                .await?;
        }
        self.remove_scoped_access(tx, &scope.ids(PlanResourceKind::Context))
            .await
    }

    async fn remove_blueprints(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        scope: &UndoScope,
    ) -> Result<(), RepositoryError> {
        let blueprints = scope.ids(PlanResourceKind::Blueprint);
        self.delete_by_ids(
            tx,
            &[
                "DELETE FROM tasks WHERE workspace_id=$1 AND kind='blueprint_migration_batch.v1' AND subject_id IN (SELECT id FROM blueprint_migration_batches WHERE workspace_id=$1 AND blueprint_id=ANY($2))",
                "DELETE FROM record_blueprint_migrations WHERE workspace_id=$1 AND blueprint_id=ANY($2)",
                "DELETE FROM blueprint_migration_batches WHERE workspace_id=$1 AND blueprint_id=ANY($2)",
                "DELETE FROM blueprint_archives WHERE workspace_id=$1 AND blueprint_id=ANY($2)",
                "DELETE FROM extension_scoped_configuration WHERE workspace_id=$1 AND blueprint_id=ANY($2)",
                "UPDATE extension_operation_runs SET connector_job_id=NULL WHERE workspace_id=$1 AND connector_job_id IN (SELECT id FROM blueprint_connector_jobs WHERE workspace_id=$1 AND blueprint_id=ANY($2))",
                "DELETE FROM blueprint_connector_jobs WHERE workspace_id=$1 AND blueprint_id=ANY($2)",
                "DELETE FROM attribute_sequences WHERE workspace_id=$1 AND blueprint_id=ANY($2)",
                "DELETE FROM audit_event_changes c USING attributes a WHERE a.workspace_id=$1 AND a.blueprint_id=ANY($2) AND c.workspace_id=$1 AND c.attribute_id=a.id",
                "DELETE FROM attributes WHERE workspace_id=$1 AND blueprint_id=ANY($2)",
                "DELETE FROM blueprints WHERE workspace_id=$1 AND id=ANY($2)",
            ],
            &blueprints,
        )
        .await?;
        let scopes: Vec<Uuid> = blueprints
            .into_iter()
            .chain(scope.records.iter().copied())
            .collect();
        self.remove_scoped_access(tx, &scopes).await
    }

    /// Drops role grants and open invitations limited to deleted targets.
    async fn remove_scoped_access(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        targets: &[Uuid],
    ) -> Result<(), RepositoryError> {
        self.delete_by_ids(
            tx,
            &[
                "DELETE FROM role_grants WHERE workspace_id=$1 AND scope_type<>'workspace' AND scope_target_id=ANY($2)",
                "UPDATE workspace_invitations SET revoked_at=now() WHERE workspace_id=$1 AND scope_type<>'workspace' AND scope_target_id=ANY($2) AND accepted_at IS NULL AND revoked_at IS NULL",
            ],
            targets,
        )
        .await
    }

    async fn remove_presentation(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        scope: &UndoScope,
    ) -> Result<(), RepositoryError> {
        self.delete_by_ids(
            tx,
            &[
                // The stored object goes once no other asset shares it.
                "INSERT INTO extension_operation_object_cleanup (object_key, workspace_id) SELECT a.object_key, a.workspace_id FROM presentation_assets a WHERE a.workspace_id=$1 AND a.id=ANY($2) AND NOT EXISTS (SELECT 1 FROM presentation_assets o WHERE o.object_key=a.object_key AND o.id<>ALL($2)) ON CONFLICT DO NOTHING",
                "UPDATE solution_pack_plan_asset_objects SET state='cleaned',updated_at=now() WHERE workspace_id=$1 AND target_id=ANY($2)",
                "DELETE FROM presentation_assets WHERE workspace_id=$1 AND id=ANY($2)",
            ],
            &scope.ids(PlanResourceKind::PresentationAsset),
        )
        .await
    }

    /// Takes the packs' shortcuts, extension placements and texts back out of
    /// the workspace settings, and leaves everything else as people set it.
    async fn remove_workspace_settings(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        scope: &UndoScope,
    ) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let blueprint_codes = scope.codes(PlanResourceKind::Blueprint);
        let mut navigation = self
            .lock_explore_navigation_in_transaction(tx, workspace_id)
            .await?;
        let entries = navigation.len();
        navigation.retain(|entry| !blueprint_codes.contains(&entry.blueprint_code));
        if navigation.len() < entries {
            self.write_explore_navigation_in_transaction(tx, workspace_id, &navigation)
                .await?;
        }
        let empty_sections: Vec<String> = scope
            .sections
            .iter()
            .filter(|section| {
                !navigation
                    .iter()
                    .any(|entry| entry.section.as_ref() == Some(section))
            })
            .cloned()
            .collect();
        self.remove_explore_navigation_sections_in_transaction(tx, workspace_id, &empty_sections)
            .await?;

        if !scope.layout.is_empty() {
            let layout = self
                .lock_workspace_extension_layout_in_transaction(tx, workspace_id)
                .await
                .map_err(solution_pack_layout_error)?;
            let layout = without_extension_layout_entries(layout, &scope.layout);
            self.write_workspace_extension_layout_in_transaction(tx, workspace_id, &layout)
                .await?;
        }

        // Texts belong to a pack, not to one application of it.
        let going: Vec<Uuid> = scope.applications.iter().map(|a| a.id).collect();
        let pack_ids: Vec<&str> = scope
            .applications
            .iter()
            .map(|a| a.pack_id.as_str())
            .collect();
        sqlx::query("DELETE FROM lexicon_entries WHERE workspace_id=$1 AND source='solution_pack' AND solution_pack_id=ANY($2) AND NOT EXISTS (SELECT 1 FROM solution_pack_applications a WHERE a.workspace_id=$1 AND a.pack_id=lexicon_entries.solution_pack_id AND a.state='completed' AND a.id<>ALL($3))")
            .bind(workspace_id)
            .bind(&pack_ids)
            .bind(&going)
            .execute(&mut **tx)
            .await?;
        Ok(())
    }

    /// Marks the applications undone and frees what they reserved. Their
    /// steps and checks stay as the history of what was applied.
    async fn settle_undone_applications(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        scope: &UndoScope,
    ) -> Result<(), RepositoryError> {
        let workspace_id = self.workspace_id.0;
        let plan_ids: Vec<Uuid> = scope.applications.iter().map(|a| a.plan_id).collect();
        expire_sample_file_staging(tx, workspace_id, &plan_ids).await?;
        self.delete_by_ids(
            tx,
            &[
                "DELETE FROM solution_pack_plan_sample_records WHERE workspace_id=$1 AND plan_id=ANY($2)",
                "DELETE FROM solution_pack_sample_dataset_reservations WHERE workspace_id=$1 AND plan_id=ANY($2)",
                "UPDATE solution_pack_plan_asset_objects SET state='cleanup_pending',updated_at=now() WHERE workspace_id=$1 AND plan_id=ANY($2) AND state IN ('uploading','staged')",
            ],
            &plan_ids,
        )
        .await?;
        sqlx::query("UPDATE solution_pack_applications SET state=$3,undone_at=clock_timestamp(),undone_by_user_id=$4,completed_at=NULL,abandoned_at=NULL,resumable_until=NULL,updated_at=clock_timestamp() WHERE workspace_id=$1 AND plan_id=ANY($2)")
            .bind(workspace_id)
            .bind(&plan_ids)
            .bind(SolutionPackApplicationState::Undone.as_str())
            .bind(self.actor_user_id())
            .execute(&mut **tx)
            .await?;
        Ok(())
    }

    /// Runs statements that take the workspace as `$1` and IDs as `$2`.
    async fn delete_by_ids(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        statements: &[&'static str],
        ids: &[Uuid],
    ) -> Result<(), RepositoryError> {
        if ids.is_empty() {
            return Ok(());
        }
        for statement in statements {
            sqlx::query(*statement)
                .bind(self.workspace_id.0)
                .bind(ids)
                .execute(&mut **tx)
                .await?;
        }
        Ok(())
    }
}

/// The layout without the packs' placements. One that was hidden, moved to
/// another list or never placed is the workspace's own choice and stays.
fn without_extension_layout_entries(
    mut layout: Value,
    entries: &[ExtensionLayoutPayloadEntry],
) -> Value {
    for entry in entries {
        let Some(outlet) = layout
            .get_mut("outlets")
            .and_then(|outlets| outlets.get_mut(&entry.outlet))
        else {
            continue;
        };
        let list = if entry.hidden { "hidden" } else { "order" };
        for list in [list, "promoted"] {
            if let Some(list) = outlet.get_mut(list).and_then(Value::as_array_mut) {
                list.retain(|contribution| contribution.as_str() != Some(&entry.contribution));
            }
        }
    }
    layout
}
