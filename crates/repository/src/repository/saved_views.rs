use super::{AttricatRepository, RepositoryError};
use attricat_domain::canonical_json::canonical_json_sha256;
use attricat_domain::states::{MembershipState, SavedViewVisibility};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::AssertSqlSafe;
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Clone, Debug, FromRow, Serialize, schemars::JsonSchema)]
pub struct SavedView {
    pub id: Uuid,
    pub owner_user_id: Uuid,
    pub kind: String,
    pub name: Option<String>,
    pub description: Option<String>,
    #[sqlx(try_from = "String")]
    pub visibility: SavedViewVisibility,
    pub state: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A saved explorer search to insert.
pub(super) struct NewSavedView<'a> {
    pub owner_user_id: Uuid,
    pub name: Option<&'a str>,
    pub description: Option<&'a str>,
    pub visibility: SavedViewVisibility,
    pub state: &'a Value,
}

const FIELDS: &str =
    "id,owner_user_id,kind,name,description,visibility,state,created_at,updated_at";

pub(super) fn state_hash(state: &Value) -> String {
    canonical_json_sha256(state).expect("JSON value serializes")
}

impl AttricatRepository {
    /// Lists named views visible to `actor`, optionally narrowed to views whose
    /// name or description contains `search` case-insensitively.
    pub async fn list_saved_views(
        &self,
        actor: Uuid,
        search: &str,
    ) -> Result<Vec<SavedView>, RepositoryError> {
        let query = format!(
            "SELECT {FIELDS} FROM saved_views WHERE workspace_id=$1 AND deleted_at IS NULL AND (owner_user_id=$2 OR visibility='workspace') AND visibility<>'link' AND ($3 = '' OR position(lower($3) in lower(coalesce(name,''))) > 0 OR position(lower($3) in lower(coalesce(description,''))) > 0) ORDER BY updated_at DESC LIMIT 100"
        );
        Ok(sqlx::query_as(AssertSqlSafe(query.as_str()))
            .bind(self.workspace_id())
            .bind(actor)
            .bind(search)
            .fetch_all(&self.pool)
            .await?)
    }

    pub async fn get_saved_view(
        &self,
        actor: Uuid,
        id: Uuid,
        link: bool,
    ) -> Result<Option<SavedView>, RepositoryError> {
        let query = format!(
            "SELECT {FIELDS} FROM saved_views WHERE workspace_id=$1 AND id=$2 AND deleted_at IS NULL AND ((visibility='link' AND $3) OR (visibility<>'link' AND NOT $3 AND (owner_user_id=$4 OR visibility='workspace')))"
        );
        Ok(sqlx::query_as(AssertSqlSafe(query.as_str()))
            .bind(self.workspace_id())
            .bind(id)
            .bind(link)
            .bind(actor)
            .fetch_optional(&self.pool)
            .await?)
    }

    pub async fn create_saved_view(
        &self,
        actor: Uuid,
        name: Option<&str>,
        description: Option<&str>,
        visibility: SavedViewVisibility,
        state: &Value,
    ) -> Result<SavedView, RepositoryError> {
        let hash = state_hash(state);
        let workspace = self.workspace_id();
        if visibility == SavedViewVisibility::Link {
            let query = format!(
                "SELECT {FIELDS} FROM saved_views WHERE workspace_id=$1 AND state_hash=$2 AND state=$3 AND visibility='link' AND deleted_at IS NULL LIMIT 1"
            );
            if let Some(view) = sqlx::query_as(AssertSqlSafe(query.as_str()))
                .bind(workspace)
                .bind(&hash)
                .bind(state)
                .fetch_optional(&self.pool)
                .await?
            {
                return Ok(view);
            }
        }
        let mut tx = self.pool.begin().await?;
        if let Some(name) = name {
            Self::ensure_saved_view_name_free(&mut tx, workspace, actor, name, None).await?;
        }
        let view = self
            .create_saved_view_in_transaction(
                &mut tx,
                Uuid::new_v4(),
                &NewSavedView {
                    owner_user_id: actor,
                    name,
                    description,
                    visibility,
                    state,
                },
            )
            .await?;
        self.commit_mutation(tx).await?;
        Ok(view)
    }

    /// Who owns a saved search a solution pack seeds when no person applies
    /// it, as when the deployment operator installs the pack: the workspace's
    /// longest-standing active owner, otherwise the person its owner
    /// invitation names, who becomes that owner on accepting. Like a search
    /// an administrator's install seeds, the owner can then edit or delete
    /// it. Holds the workspace row against a concurrent change of the owner
    /// invitation until the caller commits, so that
    /// [`Self::hand_over_unclaimed_saved_views_on`] sees the search.
    pub(super) async fn seeded_saved_view_owner_on(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ) -> Result<Option<Uuid>, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT coalesce(\
                (SELECT m.user_id FROM role_grants g JOIN workspace_memberships m ON m.workspace_id = g.workspace_id AND m.id = g.membership_id \
                  WHERE g.workspace_id = $1 AND g.role_id = $2 AND m.state = $3 ORDER BY m.created_at, m.id LIMIT 1), \
                (SELECT u.id FROM workspace_invitations i JOIN users u ON u.email = i.invitee_email \
                  WHERE i.workspace_id = $1 AND i.role_id = $2 AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > clock_timestamp() \
                  ORDER BY i.created_at DESC, i.id LIMIT 1), \
                (SELECT u.id FROM users u WHERE u.email = w.bootstrap_owner_email)) \
             FROM workspaces w WHERE w.id = $1 FOR SHARE OF w",
        )
        .bind(self.workspace_id())
        .bind(super::roles::OWNER_ROLE_ID)
        .bind(MembershipState::Active.as_str())
        .fetch_optional(&mut **tx)
        .await?
        .flatten())
    }

    /// Gives `owner` the workspace saved searches whose owners never joined
    /// the workspace. Only a pack installed before its owner accepted the
    /// invitation leaves such searches, so a replacement invitation carries
    /// them to the person it names. Returns how many changed hands.
    pub(super) async fn hand_over_unclaimed_saved_views_on(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        workspace_id: Uuid,
        owner: Uuid,
    ) -> Result<u64, RepositoryError> {
        Ok(sqlx::query(
            "UPDATE saved_views v SET owner_user_id = $2 WHERE v.workspace_id = $1 AND v.visibility = $3 AND v.deleted_at IS NULL AND v.owner_user_id <> $2 \
               AND NOT EXISTS (SELECT 1 FROM workspace_memberships m WHERE m.workspace_id = v.workspace_id AND m.user_id = v.owner_user_id)",
        )
        .bind(workspace_id)
        .bind(owner)
        .bind(SavedViewVisibility::Workspace.as_str())
        .execute(&mut **tx)
        .await?
        .rows_affected())
    }

    /// Inserts a saved view with a caller-chosen ID in the caller's
    /// transaction. The state must already be validated and normalized with
    /// [`attricat_validation::saved_search`].
    pub(super) async fn create_saved_view_in_transaction(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        id: Uuid,
        view: &NewSavedView<'_>,
    ) -> Result<SavedView, RepositoryError> {
        let query = format!(
            "INSERT INTO saved_views (id,workspace_id,owner_user_id,kind,name,description,visibility,state,state_hash) VALUES ($1,$2,$3,'explorer_search',$4,$5,$6,$7,$8) RETURNING {FIELDS}"
        );
        Ok(sqlx::query_as(AssertSqlSafe(query.as_str()))
            .bind(id)
            .bind(self.workspace_id())
            .bind(view.owner_user_id)
            .bind(view.name)
            .bind(view.description)
            .bind(view.visibility.as_str())
            .bind(view.state)
            .bind(state_hash(view.state))
            .fetch_one(&mut **tx)
            .await?)
    }

    pub async fn update_saved_view(
        &self,
        actor: Uuid,
        id: Uuid,
        name: &str,
        description: Option<&str>,
        visibility: SavedViewVisibility,
        state: &Value,
    ) -> Result<Option<SavedView>, RepositoryError> {
        let hash = state_hash(state);
        let query = format!(
            "UPDATE saved_views SET name=$4,description=$5,visibility=$6,state=$7,state_hash=$8,updated_at=now() WHERE workspace_id=$1 AND id=$2 AND owner_user_id=$3 AND visibility<>'link' AND deleted_at IS NULL RETURNING {FIELDS}"
        );
        let mut tx = self.pool.begin().await?;
        Self::ensure_saved_view_name_free(&mut tx, self.workspace_id(), actor, name, Some(id))
            .await?;
        let view = sqlx::query_as(AssertSqlSafe(query.as_str()))
            .bind(self.workspace_id())
            .bind(id)
            .bind(actor)
            .bind(name)
            .bind(description)
            .bind(visibility.as_str())
            .bind(state)
            .bind(hash)
            .fetch_optional(&mut *tx)
            .await?;
        if view.is_some() {
            self.commit_mutation(tx).await?;
        }
        Ok(view)
    }

    /// Refuses a name that another saved search the actor can see already
    /// uses, ignoring case, so the list never shows two searches alike.
    async fn ensure_saved_view_name_free(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        workspace: Uuid,
        actor: Uuid,
        name: &str,
        except: Option<Uuid>,
    ) -> Result<(), RepositoryError> {
        // Visibility differs by actor, so no unique index can hold this:
        // saves of one name serialize here until they commit instead. The
        // key folds the name exactly as the check below compares it.
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended($1::text || ':saved-view-name:' || lower(btrim($2)), 0))",
        )
        .bind(workspace)
        .bind(name)
        .execute(&mut **tx)
        .await?;
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM saved_views WHERE workspace_id=$1 AND deleted_at IS NULL AND visibility<>'link' AND (owner_user_id=$2 OR visibility='workspace') AND lower(btrim(name))=lower(btrim($3)) AND id IS DISTINCT FROM $4)",
        )
        .bind(workspace)
        .bind(actor)
        .bind(name)
        .bind(except)
        .fetch_one(&mut **tx)
        .await?;
        if taken {
            return Err(RepositoryError::SavedSearchNameTaken);
        }
        Ok(())
    }

    pub async fn delete_saved_view(&self, actor: Uuid, id: Uuid) -> Result<bool, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let result = sqlx::query(
            "UPDATE saved_views SET deleted_at=now() WHERE workspace_id=$1 AND id=$2 AND owner_user_id=$3 AND visibility<>'link' AND deleted_at IS NULL",
        )
        .bind(self.workspace_id())
        .bind(id)
        .bind(actor)
        .execute(&mut *tx)
        .await?;
        let deleted = result.rows_affected() > 0;
        if deleted {
            self.commit_mutation(tx).await?;
        }
        Ok(deleted)
    }
}
