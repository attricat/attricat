use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::{AttricatRepository, RepositoryError};
use attricat_domain::permissions::Permission;

/// Byte length of the digests stored in place of secret tokens.
pub(super) const TOKEN_DIGEST_BYTES: usize = 32;
/// The longest label of a personal API token.
pub const MAX_TOKEN_LABEL_CHARS: usize = 120;

#[derive(Debug, sqlx::FromRow)]
pub struct PersonalApiToken {
    pub id: Uuid,
    pub label: String,
    pub permissions: Vec<String>,
    pub expires_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl AttricatRepository {
    // Token issuance receives every audited, security-relevant input explicitly.
    #[allow(clippy::too_many_arguments)]
    pub async fn issue_personal_api_token(
        &self,
        token_id: Uuid,
        user_id: Uuid,
        workspace_id: Uuid,
        label: &str,
        digest: &[u8],
        permissions: &[String],
        expires_at: Option<DateTime<Utc>>,
        issuer_token_id: Option<Uuid>,
    ) -> Result<(), RepositoryError> {
        let mut tx = self.pool.begin().await?;
        Self::insert_personal_api_token_on(
            &mut tx,
            token_id,
            user_id,
            workspace_id,
            label,
            digest,
            permissions,
            expires_at,
            issuer_token_id,
        )
        .await?;
        self.commit_mutation(tx).await?;
        Ok(())
    }

    /// Issues a token inside `tx`, holding the same checks as
    /// [`Self::issue_personal_api_token`].
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn insert_personal_api_token_on(
        tx: &mut sqlx::PgConnection,
        token_id: Uuid,
        user_id: Uuid,
        workspace_id: Uuid,
        label: &str,
        digest: &[u8],
        permissions: &[String],
        expires_at: Option<DateTime<Utc>>,
        issuer_token_id: Option<Uuid>,
    ) -> Result<(), RepositoryError> {
        if label.trim() != label
            || label.is_empty()
            || label.chars().count() > MAX_TOKEN_LABEL_CHARS
            || digest.len() != TOKEN_DIGEST_BYTES
            || permissions.is_empty()
        {
            return Err(RepositoryError::NotFound("valid token input"));
        }
        // The workspace lock orders issuance with deactivation, which revokes
        // tokens: a token is either seen and revoked, or refused here.
        Self::lock_workspace_permission_on(
            &mut *tx,
            user_id,
            workspace_id,
            Permission::TokensManage,
        )
        .await
        .map_err(|error| match error {
            RepositoryError::NotFound(_) => RepositoryError::NotFound("token authority"),
            error => error,
        })?;
        // A PAT may delegate only its own authority and lifetime. Lock the
        // issuer so revocation cannot race this issuance transaction.
        if let Some(issuer) = issuer_token_id {
            let parent: Option<(Option<DateTime<Utc>>,)> = sqlx::query_as(
                "SELECT expires_at FROM personal_api_tokens WHERE id = $1 AND user_id = $2 AND workspace_id = $3 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > clock_timestamp()) FOR UPDATE",
            ).bind(issuer).bind(user_id).bind(workspace_id).fetch_optional(&mut *tx).await?;
            let Some((parent_expiry,)) = parent else {
                return Err(RepositoryError::TokenPermissionsUnavailable);
            };
            if parent_expiry.is_some_and(|parent| {
                expires_at.is_none_or(|child| child.timestamp_micros() > parent.timestamp_micros())
            }) {
                return Err(RepositoryError::TokenPermissionsUnavailable);
            }
            let allowed: bool = sqlx::query_scalar(
                "SELECT NOT EXISTS (SELECT 1 FROM unnest($2::text[]) requested(permission) WHERE NOT EXISTS (SELECT 1 FROM personal_api_token_permissions p WHERE p.token_id = $1 AND p.permission_code = requested.permission)) AND EXISTS (SELECT 1 FROM personal_api_token_permissions WHERE token_id = $1 AND permission_code = 'tokens.manage')",
            ).bind(issuer).bind(permissions).fetch_one(&mut *tx).await?;
            if !allowed {
                return Err(RepositoryError::TokenPermissionsUnavailable);
            }
        }
        // Keep issuance aligned with the token-permissions UI: a personal token
        // may only contain permissions currently granted to its owner. Route
        // authorization still rechecks live scoped grants when the token is used.
        let available: i64 = sqlx::query_scalar(
            "SELECT count(DISTINCT rp.permission_code) FROM workspace_memberships m JOIN role_grants g ON g.membership_id = m.id AND g.workspace_id = m.workspace_id JOIN role_permissions rp ON rp.role_id = g.role_id WHERE m.user_id = $1 AND m.workspace_id = $2 AND m.state = 'active' AND rp.permission_code = ANY($3)",
        )
        .bind(user_id)
        .bind(workspace_id)
        .bind(permissions)
        .fetch_one(&mut *tx)
        .await?;
        if available != permissions.len() as i64 {
            return Err(RepositoryError::TokenPermissionsUnavailable);
        }
        // The count check above rejects duplicate permissions, so the token
        // and its permission rows are inserted by one statement.
        sqlx::query("WITH token AS (INSERT INTO personal_api_tokens (id, user_id, workspace_id, label, token_digest, expires_at, issuer_token_id) VALUES ($1, $2, $3, $4, $5, $6, $8) RETURNING id) INSERT INTO personal_api_token_permissions (token_id, permission_code) SELECT token.id, permission FROM token CROSS JOIN unnest($7::text[]) AS permission").bind(token_id).bind(user_id).bind(workspace_id).bind(label).bind(digest).bind(expires_at).bind(permissions).bind(issuer_token_id).execute(&mut *tx).await?;
        Ok(())
    }

    pub async fn list_personal_api_tokens(
        &self,
        user_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<Vec<PersonalApiToken>, RepositoryError> {
        Ok(sqlx::query_as("SELECT token.id, token.label, coalesce(array_agg(permission.permission_code ORDER BY permission.permission_code) FILTER (WHERE permission.permission_code IS NOT NULL), ARRAY[]::text[]) AS permissions, token.expires_at, token.revoked_at, token.last_used_at, token.created_at FROM personal_api_tokens token LEFT JOIN personal_api_token_permissions permission ON permission.token_id = token.id WHERE token.user_id = $1 AND token.workspace_id = $2 GROUP BY token.id ORDER BY token.created_at DESC").bind(user_id).bind(workspace_id).fetch_all(&self.pool).await?)
    }

    pub async fn revoke_personal_api_token(
        &self,
        token_id: Uuid,
        user_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<bool, RepositoryError> {
        let mut tx = self.pool.begin().await?;
        let revoked = sqlx::query("UPDATE personal_api_tokens SET revoked_at = clock_timestamp() WHERE id = $1 AND user_id = $2 AND workspace_id = $3 AND revoked_at IS NULL").bind(token_id).bind(user_id).bind(workspace_id).execute(&mut *tx).await?.rows_affected() == 1;
        if revoked {
            // Delegated access ends with its source: every token this one
            // issued, and the tokens those issued, are revoked with it. One
            // statement sees only the tokens committed when it started, and
            // issuance locks only its direct issuer, so repeat until a fresh
            // snapshot finds no token left; the rows revoked so far stay
            // locked, so a later issuance from them fails its recheck.
            loop {
                // no-workspace-filter: delegated tokens end with the token that issued them, which a request already scoped
                let revoked_descendants = sqlx::query("WITH RECURSIVE issued (id) AS (SELECT id FROM personal_api_tokens WHERE issuer_token_id = $1 UNION SELECT token.id FROM personal_api_tokens token JOIN issued ON token.issuer_token_id = issued.id) UPDATE personal_api_tokens SET revoked_at = clock_timestamp() WHERE id IN (SELECT id FROM issued) AND revoked_at IS NULL").bind(token_id).execute(&mut *tx).await?.rows_affected();
                if revoked_descendants == 0 {
                    break;
                }
            }
            self.commit_mutation(tx).await?;
        }
        Ok(revoked)
    }
}

/// A valid personal API token and the permissions it carried when it was
/// authenticated.
#[derive(Clone, Debug)]
pub struct AuthenticatedToken {
    pub id: Uuid,
    pub user_id: Uuid,
    pub workspace_id: Uuid,
    pub permissions: std::collections::HashSet<String>,
    /// The token workspace's cache generations.
    pub generations: Option<super::WorkspaceGenerations>,
    /// The operator suspended the token's workspace.
    pub workspace_suspended: bool,
}

impl<S: super::RepositoryScope> AttricatRepository<S> {
    pub async fn authenticate_personal_api_token(
        &self,
        digest: &[u8],
    ) -> Result<Option<AuthenticatedToken>, RepositoryError> {
        // Credential validity is independent of usage accounting. Normal
        // requests only read; at most one update per minute is needed per PAT.
        // The token's permissions come back with the credential so request
        // authorization checks them in memory instead of re-reading the token.
        #[allow(clippy::type_complexity)]
        let token: Option<(Uuid, Uuid, Uuid, bool, Vec<String>, Option<i64>, Option<i64>, Option<i64>, Option<i64>, bool)> = sqlx::query_as(
            // no-workspace-filter: the secret token digest selects the token and so its workspace
            "SELECT t.id, t.user_id, t.workspace_id, (t.last_used_at IS NULL OR t.last_used_at < clock_timestamp() - interval '1 minute'), ARRAY(SELECT p.permission_code FROM personal_api_token_permissions p WHERE p.token_id = t.id), w.attricat_generation, w.contexts_generation, w.extensions_generation, w.access_generation, COALESCE(w.suspended_at IS NOT NULL, false) FROM personal_api_tokens t JOIN users u ON u.id = t.user_id LEFT JOIN workspaces w ON w.id = t.workspace_id AND w.deleted_at IS NULL WHERE t.token_digest = $1 AND t.revoked_at IS NULL AND (t.expires_at IS NULL OR t.expires_at > clock_timestamp()) AND u.kind = 'person' AND u.state = 'active'",
        ).bind(digest).fetch_optional(&self.pool).await?;
        let Some((
            id,
            user,
            workspace,
            touch,
            permissions,
            attricat,
            contexts,
            extensions,
            access,
            workspace_suspended,
        )) = token
        else {
            return Ok(None);
        };
        // A deleted workspace has no generations, so no cached state applies.
        let generations =
            super::WorkspaceGenerations::from_columns(attricat, contexts, extensions, access);
        // A refused request does not count as using the token.
        if touch && !workspace_suspended {
            sqlx::query("UPDATE personal_api_tokens SET last_used_at = clock_timestamp() WHERE id = $1 AND workspace_id = $2 AND (last_used_at IS NULL OR last_used_at < clock_timestamp() - interval '1 minute')")
                .bind(id).bind(workspace).execute(&self.pool).await?;
        }
        Ok(Some(AuthenticatedToken {
            id,
            user_id: user,
            workspace_id: workspace,
            permissions: permissions.into_iter().collect(),
            generations,
            workspace_suspended,
        }))
    }

    /// Delegation must not turn a restricted request token into the owner's
    /// full authority. Reuse the mutation connection and lock the credential
    /// so a concurrent revocation cannot race a successful delegation.
    pub(super) async fn ensure_token_can_delegate_on(
        &self,
        connection: &mut sqlx::PgConnection,
        user_id: Uuid,
        workspace_id: Uuid,
        permissions: &[String],
    ) -> Result<(), RepositoryError> {
        let actor = self.authorization_actor.or_else(|| {
            let audit = self.audit_context.as_ref()?;
            Some(super::AuthorizationActor {
                user_id: audit.actor_user_id?,
                token_id: audit.actor_token_id,
            })
        });
        let Some(actor) = actor.filter(|actor| actor.token_id.is_some()) else {
            return Ok(());
        };
        if actor.user_id != user_id {
            return Err(RepositoryError::TokenPermissionsUnavailable);
        }
        let token = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM personal_api_tokens WHERE id=$1 AND user_id=$2 AND workspace_id=$3 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > clock_timestamp()) FOR SHARE",
        ).bind(actor.token_id).bind(user_id).bind(workspace_id)
            .fetch_optional(&mut *connection).await?;
        let Some(token) = token else {
            return Err(RepositoryError::TokenPermissionsUnavailable);
        };
        let allowed: bool = sqlx::query_scalar(
            "SELECT NOT EXISTS (SELECT 1 FROM unnest($2::text[]) requested(permission) WHERE NOT EXISTS (SELECT 1 FROM personal_api_token_permissions p WHERE p.token_id=$1 AND p.permission_code=requested.permission))",
        ).bind(token).bind(permissions).fetch_one(connection).await?;
        if !allowed {
            return Err(RepositoryError::TokenPermissionsUnavailable);
        }
        Ok(())
    }

    /// Hold the role stable until the delegating mutation commits.
    pub(super) async fn ensure_token_can_delegate_role_on(
        &self,
        connection: &mut sqlx::PgConnection,
        user_id: Uuid,
        workspace_id: Uuid,
        role_id: Uuid,
    ) -> Result<(), RepositoryError> {
        sqlx::query(
            "SELECT id FROM roles WHERE id=$1 AND (is_system OR workspace_id=$2) FOR SHARE",
        )
        .bind(role_id)
        .bind(workspace_id)
        .fetch_optional(&mut *connection)
        .await?
        .ok_or(RepositoryError::NotFound("workspace role"))?;
        let permissions = sqlx::query_scalar::<_, String>(
            "SELECT permission_code FROM role_permissions WHERE role_id=$1",
        )
        .bind(role_id)
        .fetch_all(&mut *connection)
        .await?;
        self.ensure_token_can_delegate_on(connection, user_id, workspace_id, &permissions)
            .await
    }

    pub async fn personal_api_token_permissions(
        &self,
        token_id: Uuid,
    ) -> Result<Vec<String>, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT permission_code FROM personal_api_token_permissions WHERE token_id = $1",
        )
        .bind(token_id)
        .fetch_all(&self.pool)
        .await?)
    }
}
