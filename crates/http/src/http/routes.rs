//! The member API's routes by area, mounted by [`super::router`].

use aide::axum::{
    ApiRouter,
    routing::{delete, get, patch, post, put},
};

use super::*;

/// Every route behind member authorization.
pub(super) fn member_routes() -> ApiRouter<AppState> {
    ApiRouter::new()
        .merge(agent_routes())
        .merge(extensions_routes())
        .merge(solution_packs_routes())
        .merge(account_routes())
        .merge(workspace_routes())
        .merge(automation_routes())
        .merge(blueprints_routes())
        .merge(records_routes())
}

/// Agent conversations, runs and approvals.
fn agent_routes() -> ApiRouter<AppState> {
    ApiRouter::new()
        .api_route("/agent/conversations", post(agents::create_conversation))
        .api_route(
            "/agent/conversations/search",
            get(agents::search_conversations),
        )
        .api_route(
            "/agent/conversations/{conversation_id}",
            get(agents::get_conversation)
                .patch(agents::update_conversation)
                .delete(agents::delete_conversation),
        )
        .api_route(
            "/agent/conversations/{conversation_id}/auto-approval",
            put(agents::set_auto_approval),
        )
        .api_route(
            "/agent/conversations/{conversation_id}/messages",
            get(agents::list_messages).post(agents::send_message),
        )
        .api_route(
            "/agent/conversations/{conversation_id}/uploads",
            // The handler streams each file to disk and enforces
            // `max_upload_file_bytes` and `max_upload_files` itself.
            post(files::upload_conversation)
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(axum::middleware::from_fn(
                    multipart_limit::limit_multipart_framing,
                )),
        )
        .api_route(
            "/agent/conversations/{conversation_id}/runs",
            get(agents::list_runs),
        )
        .api_route("/agent/runs/{run_id}", get(agents::get_run))
        .api_route("/agent/runs/{run_id}/events", get(agents::stream_events))
        .api_route("/agent/approvals", get(agents::list_pending_approvals))
        .api_route(
            "/agent/tool-calls/{tool_call_id}/approve",
            post(agents::approve),
        )
        .api_route(
            "/agent/tool-calls/{tool_call_id}/reject",
            post(agents::reject),
        )
        .api_route("/agent/smart-fill", post(records::smart_fill_record_form))
        .route_layer(axum::middleware::from_fn(agents::require_agents_enabled))
}

/// Extensions: registries, lifecycle, operations, connections and exports.
fn extensions_routes() -> ApiRouter<AppState> {
    ApiRouter::new()
        .api_route(
            "/extension-registries",
            get(extension_registries::list).post(extension_registries::create),
        )
        .api_route(
            "/extension-registries/discover",
            get(extension_registries::discover),
        )
        .api_route(
            "/extension-registries/updates",
            get(extension_registries::updates),
        )
        .api_route(
            "/extension-registries/extensions/{owner}/{repository}",
            get(extension_registries::extension_details),
        )
        .api_route(
            "/extension-registries/extensions/{owner}/{repository}/icon",
            get(extension_registries::extension_icon),
        )
        .api_route(
            "/extension-registries/{id}",
            delete(extension_registries::remove),
        )
        .api_route(
            "/extensions",
            get(extensions::list).post(extensions::install),
        )
        .api_route(
            "/extensions/{extension_id}/upgrade-archive",
            post(extensions::upgrade_archive).layer(axum::extract::DefaultBodyLimit::max(
                MAX_EXTENSION_ARCHIVE_BYTES,
            )),
        )
        .api_route(
            "/extensions/sideload",
            post(extensions::sideload).layer(axum::extract::DefaultBodyLimit::max(
                MAX_EXTENSION_ARCHIVE_BYTES,
            )),
        )
        .api_route("/extensions/runtime", get(extensions::runtime))
        .api_route(
            "/extension-operation-runs",
            get(extensions::list_operation_runs),
        )
        .api_route(
            "/extension-operation-runs/{id}",
            get(extensions::get_operation_run),
        )
        .api_route(
            "/extension-operation-runs/{run_id}/artifacts",
            get(extensions::list_operation_artifacts),
        )
        .api_route(
            "/extension-operation-runs/{run_id}/deliveries",
            get(extensions::list_operation_deliveries),
        )
        .api_route(
            "/extension-operation-runs/{run_id}/artifacts/{artifact_id}/download",
            get(extensions::download_operation_artifact),
        )
        .api_route(
            "/extension-operation-runs/{id}/cancel",
            post(extensions::cancel_operation),
        )
        .api_route(
            "/extension-operation-runs/{id}/replay",
            post(extensions::replay_operation),
        )
        .api_route(
            "/workspace/extensions-mode",
            put(extensions::set_workspace_mode),
        )
        .api_route(
            "/workspace/extension-allowlist",
            get(extensions::workspace_extension_allowlist),
        )
        .api_route(
            "/extensions/{extension_id}",
            get(extensions::detail).delete(extensions::remove),
        )
        .api_route(
            "/extensions/{extension_id}/configuration-editor",
            get(extensions::configuration_editor),
        )
        .api_route(
            "/extensions/{extension_id}/configuration-editor-artifact",
            get(extensions::configuration_editor_artifact),
        )
        .api_route(
            "/extensions/{extension_id}/upgrade",
            post(extensions::upgrade),
        )
        .api_route(
            "/extensions/{extension_id}/configure",
            put(extensions::configure),
        )
        .api_route("/extensions/{extension_id}/grants", post(extensions::grant))
        .api_route(
            "/extensions/{extension_id}/grants/{grant_kind}/{grant_id}",
            delete(extensions::revoke),
        )
        .api_route(
            "/extensions/{extension_id}/enable",
            post(extensions::enable),
        )
        .api_route(
            "/extensions/{extension_id}/disable",
            post(extensions::disable),
        )
        .api_route(
            "/extensions/{extension_id}/quarantine",
            post(extensions::quarantine),
        )
        .api_route(
            "/extensions/{extension_id}/operations",
            post(extensions::start_operation),
        )
        .api_route(
            "/extensions/{extension_id}/operation-schedules",
            post(extensions::create_operation_schedule),
        )
        .api_route(
            "/blueprints/{blueprint_id}/connector-jobs",
            get(extensions::list_blueprint_connector_jobs),
        )
        .api_route(
            "/blueprint-connector-jobs/{id}/run",
            post(extensions::run_blueprint_connector_job),
        )
        .api_route(
            "/extension-operation-schedules",
            get(extensions::list_operation_schedules),
        )
        .api_route(
            "/extension-operation-schedules/{id}",
            patch(extensions::update_operation_schedule),
        )
        .api_route(
            "/extensions/{extension_id}/dev-server-artifact",
            put(extensions::dev_server_artifact).layer(axum::extract::DefaultBodyLimit::max(
                MAX_EXTENSION_ARCHIVE_BYTES,
            )),
        )
        .api_route(
            "/extensions/{extension_id}/{contribution_id}/input-uploads",
            // Streams and limits the file itself, like record uploads.
            post(files::upload_extension_input)
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(axum::middleware::from_fn(
                    multipart_limit::limit_multipart_framing,
                )),
        )
        .api_route(
            "/extensions/{extension_id}/dev-artifact",
            put(extensions::dev_artifact).layer(axum::extract::DefaultBodyLimit::max(
                crate::extensions::MAX_NATIVE_ARTIFACT_BYTES,
            )),
        )
        .api_route(
            "/extensions/{extension_id}/{contribution_id}/command",
            post(extensions::command),
        )
        .api_route(
            "/extensions/{extension_id}/{contribution_id}/operations",
            post(extension_runs::start),
        )
        .api_route(
            "/extensions/{extension_id}/export-status",
            get(extension_exports::extension_export_status),
        )
        .api_route(
            "/extensions/{extension_id}/failures/runs",
            get(extension_failures::run_failures),
        )
        .api_route(
            "/extensions/{extension_id}/failures/deliveries",
            get(extension_failures::delivery_failures),
        )
        .api_route(
            "/extension-failures/runs",
            get(extension_failures::all_run_failures),
        )
        .api_route(
            "/extension-failures/deliveries",
            get(extension_failures::all_delivery_failures),
        )
        .api_route(
            "/extensions/{extension_id}/lifecycle",
            get(extensions::lifecycle),
        )
        .api_route(
            "/extensions/{extension_id}/export-status/retry",
            post(extension_exports::retry_export),
        )
        .api_route(
            "/export-status",
            get(extension_exports::workspace_export_status),
        )
        .api_route(
            "/extensions/{extension_id}/connections",
            get(extension_exports::list_connections).post(extension_exports::create_connection),
        )
        .api_route(
            "/extensions/{extension_id}/connections/{connection}",
            patch(extension_exports::update_connection)
                .delete(extension_exports::delete_connection),
        )
        .api_route(
            "/extensions/{extension_id}/connections/{connection}/device-authorization",
            post(extension_exports::start_device_authorization),
        )
        .api_route(
            "/extensions/{extension_id}/connections/{connection}/device-authorization/poll",
            post(extension_exports::poll_device_authorization),
        )
        .api_route(
            "/extensions/{extension_id}/connections/{connection}/authorization",
            post(extension_exports::start_browser_authorization),
        )
        .api_route(
            "/extensions/{extension_id}/connections/{connection}/authorization-code",
            post(extension_exports::exchange_authorization_code),
        )
        .api_route(
            "/extensions/{extension_id}/connections/{connection}/test",
            post(extension_exports::test_connection),
        )
        .api_route(
            "/extensions/{extension_id}/host-permission-budgets",
            get(extension_exports::list_budgets),
        )
        .api_route(
            "/extensions/{extension_id}/host-permission-budgets/{host_permission_id}",
            put(extension_exports::set_budget).delete(extension_exports::clear_budget),
        )
        .api_route(
            "/blueprint-connector-jobs/{id}/resync",
            post(extension_exports::resync_connector_job),
        )
        .api_route(
            "/extensions/{extension_id}/exports/{export_id}/preview",
            post(extension_exports::preview_export),
        )
        .api_route(
            "/public/extension-files/{token}",
            get(extension_exports::public_file),
        )
        .api_route(
            "/public/extension-oauth/callback",
            get(extension_exports::oauth_callback),
        )
        .api_route(
            "/public/extension-webhooks/{token}",
            get(extension_webhooks::receive).post(extension_webhooks::receive),
        )
        .api_route(
            "/extensions/{extension_id}/secrets",
            get(extension_secrets::list),
        )
        .api_route(
            "/extensions/{extension_id}/secrets/{name}",
            put(extension_secrets::put).delete(extension_secrets::delete),
        )
        .api_route(
            "/extensions/{extension_id}/webhook-endpoints",
            get(extension_webhooks::list_endpoints).post(extension_webhooks::create_endpoint),
        )
        .api_route(
            "/extensions/{extension_id}/webhook-endpoints/{endpoint}",
            delete(extension_webhooks::delete_endpoint),
        )
        .api_route(
            "/extensions/{extension_id}/webhook-endpoints/{endpoint}/rotate",
            post(extension_webhooks::rotate_endpoint),
        )
        .api_route(
            "/extensions/{extension_id}/annotation-namespace",
            get(extension_runs::annotation_namespace)
                .post(extension_runs::adopt_annotation_namespace),
        )
        .api_route(
            "/extensions/{extension_id}/annotation-namespace/records/{record_id}",
            post(extension_runs::repair_annotations),
        )
        .api_route("/extension-runs", get(extension_runs::list))
        .api_route("/extension-runs/{run_id}", get(extension_runs::detail))
        .api_route(
            "/extension-runs/{run_id}/cancel",
            post(extension_runs::cancel),
        )
        .api_route(
            "/extension-runs/{run_id}/artifacts/{artifact_id}/download",
            get(extension_runs::download),
        )
        .api_route(
            "/extensions/{extension_id}/{contribution_id}/storage/{release_id}",
            post(extensions::storage),
        )
        .api_route(
            "/extensions/{extension_id}/{contribution_id}/artifact",
            get(extensions::artifact),
        )
        .api_route(
            "/extensions/{extension_id}/{contribution_id}/frame-failures",
            post(extensions::frame_failure),
        )
        .api_route(
            "/extensions/{extension_id}/field-notes-source",
            get(extension_field_notes::client_source),
        )
        .api_route(
            "/workspace/extension-layout",
            get(extensions::workspace_extension_layout)
                .put(extensions::update_workspace_extension_layout),
        )
        .api_route(
            "/publication-channels",
            get(contexts::list_publication_channels),
        )
        .api_route(
            "/publication-channels/{context_id}",
            put(contexts::set_publication_channel),
        )
}

/// Solution packs and presentation assets.
fn solution_packs_routes() -> ApiRouter<AppState> {
    ApiRouter::new()
        .api_route("/presentation-assets", get(presentation_assets::list))
        .api_route(
            "/presentation-assets/{asset_id}",
            get(presentation_assets::get),
        )
        .api_route(
            "/presentation-assets/{asset_id}/content",
            get(presentation_assets::content),
        )
        .api_route(
            "/solution-packs/inspect",
            post(solution_packs::inspect).layer(axum::extract::DefaultBodyLimit::max(
                MAX_SOLUTION_PACK_ARCHIVE_BYTES,
            )),
        )
        .api_route(
            "/solution-packs/catalog",
            get(solution_pack_installs::catalog),
        )
        .api_route(
            "/solution-packs/catalog/{pack_id}/icon",
            get(solution_pack_installs::catalog_icon),
        )
        .api_route(
            "/solution-packs/installs",
            get(solution_pack_installs::list).post(solution_pack_installs::create),
        )
        .api_route(
            "/solution-packs/installs/{install_id}",
            get(solution_pack_installs::get),
        )
        .api_route(
            "/solution-packs/installs/{install_id}/start",
            post(solution_pack_installs::start),
        )
        .api_route(
            "/solution-packs/applications/{application_id}/undo",
            get(solution_pack_installs::preview_undo).post(solution_pack_installs::undo),
        )
        .api_route(
            "/solution-packs/plans",
            post(solution_packs::create_plan).layer(axum::extract::DefaultBodyLimit::max(
                MAX_SOLUTION_PACK_ARCHIVE_BYTES + SOLUTION_PACK_PLAN_FIELDS_BYTES,
            )),
        )
        .api_route(
            "/solution-packs/plans/{plan_id}",
            get(solution_packs::get_plan),
        )
        .api_route(
            "/solution-packs/plans/{plan_id}/apply",
            post(solution_packs::apply_plan),
        )
        .api_route(
            "/solution-packs/applications",
            get(solution_packs::list_applications),
        )
        .api_route(
            "/solution-packs/applications/{application_id}",
            get(solution_packs::get_application),
        )
        .api_route(
            "/solution-packs/applications/{application_id}/abandon",
            post(solution_packs::abandon_application),
        )
        .api_route(
            "/solution-packs/applications/{application_id}/checks",
            get(solution_packs::list_check_runs).post(solution_packs::rerun_checks),
        )
        .api_route(
            "/solution-packs/applications/{application_id}/checks/{run_id}",
            get(solution_packs::get_check_run),
        )
}

/// Sign-in, sessions, notifications and personal tokens.
fn account_routes() -> ApiRouter<AppState> {
    ApiRouter::new()
        .api_route("/system/health", get(system::health))
        .api_route("/auth/sample-logins", get(sessions::sample_logins))
        .api_route("/client-config", get(client_config::client_config))
        .api_route("/auth/discover", post(sessions::discover))
        .api_route("/auth/login", post(sessions::login))
        .api_route("/auth/login/two-step", post(sessions::login_two_step))
        .api_route("/auth/login/workspace", post(sessions::login_workspace))
        .api_route("/auth/workspaces", get(sessions::account_workspaces))
        .api_route("/auth/workspaces/switch", post(sessions::switch_workspace))
        .api_route("/auth/two-step", get(two_step::status))
        .api_route("/auth/two-step/totp", post(two_step::begin_totp))
        .api_route("/auth/two-step/totp/confirm", post(two_step::confirm_totp))
        .api_route(
            "/auth/two-step/recovery-codes",
            post(two_step::regenerate_recovery_codes),
        )
        .api_route("/auth/two-step/disable", post(two_step::disable))
        .api_route("/auth/two-step/verify", post(two_step::verify_session))
        .api_route(
            "/workspace/two-step-requirement",
            get(two_step::requirement).put(two_step::set_requirement),
        )
        .api_route(
            "/auth/password-reset",
            post(sessions::request_password_reset),
        )
        .api_route(
            "/auth/password-reset/inspect",
            post(sessions::inspect_password_reset),
        )
        .api_route(
            "/auth/password-reset/confirm",
            post(sessions::confirm_password_reset),
        )
        .api_route("/auth/session", get(sessions::current_session))
        .api_route("/auth/access", post(sessions::check_access))
        .api_route("/auth/preferences", patch(sessions::update_preferences))
        .api_route(
            "/auth/display-name",
            put(sessions::update_display_name).delete(sessions::clear_display_name),
        )
        .api_route(
            "/auth/avatar",
            put(files::upload_avatar)
                .delete(files::delete_avatar)
                .layer(axum::extract::DefaultBodyLimit::max(
                    files::AVATAR_MAX_BODY_BYTES,
                )),
        )
        .api_route("/notifications", get(notifications::list))
        .api_route(
            "/notifications/unread-count",
            get(notifications::unread_count),
        )
        .api_route(
            "/notifications/read-all",
            post(notifications::mark_all_read),
        )
        .api_route(
            "/notifications/{notification_id}",
            get(notifications::get)
                .patch(notifications::update)
                .delete(notifications::delete),
        )
        .api_route("/auth/oidc/start", post(oidc::start))
        .api_route("/auth/oidc/callback/{workspace_id}", get(oidc::callback))
        .api_route("/auth/oidc/invitation", post(oidc::invitation_options))
        .api_route("/auth/oidc/link", get(oidc::link_status).post(oidc::link))
        .api_route("/auth/cli-login/requests", post(cli_login::start))
        .api_route("/auth/cli-login/token", post(cli_login::redeem))
        .api_route("/auth/cli-login/requests/{user_code}", get(cli_login::show))
        .api_route(
            "/auth/cli-login/requests/{user_code}/approve",
            post(cli_login::approve),
        )
        .api_route(
            "/auth/cli-login/requests/{user_code}/deny",
            post(cli_login::deny),
        )
        .api_route("/auth/logout", post(sessions::logout))
        .api_route("/auth/renew", post(sessions::renew))
        .api_route("/auth/password", post(sessions::change_password))
        .api_route("/auth/account/delete", post(sessions::delete_account))
        .api_route("/onboarding/complete", post(members::complete_onboarding))
        .api_route(
            "/personal-access-tokens",
            get(tokens::list).post(tokens::create),
        )
        .api_route("/personal-access-tokens/{token_id}", delete(tokens::revoke))
}

/// Workspace settings, members, health and audit.
fn workspace_routes() -> ApiRouter<AppState> {
    ApiRouter::new()
        .api_route(
            "/workspace/members/{member_id}/identity",
            delete(oidc::unlink_member),
        )
        .api_route(
            "/data-health/background-processing",
            get(data_health::background_processing_status),
        )
        .api_route(
            "/data-health/summary",
            get(data_health::data_health_summary),
        )
        .api_route(
            "/data-health/blueprints",
            get(data_health::data_health_blueprints),
        )
        .api_route(
            "/data-health/freshness",
            get(data_health::data_health_freshness),
        )
        .api_route(
            "/data-health/completeness",
            get(data_health::data_health_completeness),
        )
        .api_route(
            "/data-health/contexts",
            get(data_health::data_health_contexts),
        )
        .api_route(
            "/data-health/relationships",
            get(data_health::data_health_relationships),
        )
        .api_route(
            "/data-health/storage",
            get(data_health::data_health_storage),
        )
        .api_route(
            "/data-health/refresh",
            post(data_health::refresh_data_health),
        )
        .api_route("/audit-events", get(audit_events::list))
        .api_route(
            "/lexicon/entries",
            get(lexicon::list)
                .put(lexicon::upsert)
                .delete(lexicon::delete),
        )
        .api_route("/lexicon/export", get(lexicon::export))
        .api_route(
            "/lexicon/import",
            post(lexicon::import).layer(axum::extract::DefaultBodyLimit::max(
                lexicon::MAX_IMPORT_BYTES,
            )),
        )
        .api_route("/lexicon/report", get(lexicon::report))
        .api_route(
            "/saved-views",
            get(saved_views::list).post(saved_views::create),
        )
        .api_route(
            "/saved-views/{id}",
            get(saved_views::get)
                .put(saved_views::update)
                .delete(saved_views::delete),
        )
        .api_route("/view-state-links", post(saved_views::create_link))
        .api_route("/view-state-links/{id}", get(saved_views::get_link))
        .api_route(
            "/event-deliveries/dead-letters",
            get(event_deliveries::list),
        )
        .api_route(
            "/event-deliveries/{consumer_id}/{event_id}/replay",
            post(event_deliveries::replay),
        )
        .api_route(
            "/workspace/identity-provider",
            get(identity_providers::get)
                .put(identity_providers::put)
                .patch(identity_providers::patch)
                .delete(identity_providers::delete),
        )
        .api_route("/workspace/roles", get(roles::list).post(roles::create))
        .api_route(
            "/workspace/navigation",
            get(workspace_navigation::configured).put(workspace_navigation::update),
        )
        .api_route(
            "/workspace/agent-settings",
            get(agent_settings::configured).put(agent_settings::update),
        )
        .api_route("/workspace/agent-usage", get(agent_settings::usage))
        .api_route(
            "/workspace/tag-colors",
            get(tag_colors::get).patch(tag_colors::update),
        )
        .api_route("/workspace/catalog-reset", post(catalog_reset::reset))
        .api_route("/workspace/usage", get(workspace_usage::get))
        .api_route(
            "/workspace/exports",
            get(workspace_exports::list).post(workspace_exports::start),
        )
        .api_route(
            "/workspace/exports/{workspace_export_id}",
            get(workspace_exports::get),
        )
        .api_route(
            "/workspace/exports/{workspace_export_id}/download",
            get(workspace_exports::download),
        )
        .api_route(
            "/workspace/navigation/sidebar",
            get(workspace_navigation::sidebar),
        )
        .api_route(
            "/workspace/assignable-roles",
            get(roles::list_assignable_roles),
        )
        .api_route("/workspace/permissions", get(roles::list_permissions))
        .api_route(
            "/workspace/token-permissions",
            get(roles::list_token_permissions),
        )
        .api_route(
            "/workspace/grant-targets/{scope_type}",
            get(roles::list_grant_targets),
        )
        .api_route("/workspace/roles/{role_id}", put(roles::update))
        .api_route(
            "/workspace/roles/{role_id}/duplicate",
            post(roles::duplicate),
        )
        .api_route("/workspace/roles/{role_id}/retire", post(roles::retire))
        .api_route("/directory", get(teams::directory))
        .api_route("/directory/users/{user_id}", get(teams::directory_user))
        .api_route("/workspace/teams", get(teams::list).post(teams::create))
        .api_route(
            "/workspace/teams/{team_id}",
            patch(teams::update).delete(teams::delete),
        )
        .api_route("/workspace/members", get(members::list_members))
        .api_route(
            "/workspace/members/{member_id}",
            put(members::update_member),
        )
        .api_route(
            "/workspace/members/{member_id}/grants",
            post(members::grant_role),
        )
        .api_route(
            "/workspace/members/{member_id}/grants/{grant_id}",
            delete(members::revoke_role),
        )
        .api_route(
            "/workspace/members/{member_id}/transfer-ownership",
            post(members::transfer_ownership),
        )
        .api_route(
            "/workspace/invitations",
            get(members::list_invitations).post(members::create_invitation),
        )
        .api_route("/workspace/users", post(members::create_workspace_user))
        .api_route(
            "/workspace/invitations/{invitation_id}",
            delete(members::revoke_invitation),
        )
        .api_route(
            "/workspace/invitations/accept",
            post(members::accept_invitation),
        )
}

/// Rules and workflows.
fn automation_routes() -> ApiRouter<AppState> {
    ApiRouter::new()
        .api_route("/rules", get(rules::list).post(rules::create))
        .api_route("/rules/validate", post(rules::validate))
        .api_route("/rules/{rule_id}", get(rules::get).put(rules::update))
        .api_route("/rules/{rule_id}/revisions", get(rules::revisions))
        .api_route("/rules/{rule_id}/revisions/{version}", get(rules::revision))
        .api_route("/rules/{rule_id}/enable", post(rules::enable))
        .api_route("/rules/{rule_id}/disable", post(rules::disable))
        .api_route("/rules/{rule_id}/run-now", post(rules::run_now))
        .api_route("/rule-runs", get(rules::list_runs))
        .api_route("/rule-runs/{run_id}", get(rules::get_run))
        .api_route("/rule-runs/{run_id}/replay", post(rules::replay_run))
        .api_route("/rule-findings", get(rules::findings))
        .api_route("/rule-findings/count", get(rules::finding_count))
        .api_route("/rule-findings/recheck", post(rules::recheck_record))
        .api_route("/rule-findings/acknowledge", post(rules::acknowledge_many))
        .api_route(
            "/rule-findings/{finding_id}/acknowledge",
            post(rules::acknowledge),
        )
        .api_route("/workflows", get(workflows::list).post(workflows::create))
        .api_route("/workflows/validate", post(workflows::validate))
        .api_route("/workflows/{workflow_id}", get(workflows::get))
        .api_route(
            "/workflows/{workflow_id}/versions",
            get(workflows::list_versions).post(workflows::create_revision),
        )
        .api_route(
            "/workflows/{workflow_id}/versions/{version}",
            get(workflows::get_version),
        )
        .api_route(
            "/workflows/{workflow_id}/versions/{version}/publish",
            post(workflows::publish),
        )
        .api_route(
            "/workflows/{workflow_id}/versions/{version}/enable",
            post(workflows::enable),
        )
        .api_route("/workflows/{workflow_id}/run-now", post(workflows::run_now))
        .api_route("/workflows/{workflow_id}/disable", post(workflows::disable))
        .api_route("/workflow-runs", get(workflows::list_runs))
        .api_route("/workflow-runs/summary", get(workflows::run_summaries))
        .api_route(
            "/workflow-runs/{run_id}/targets",
            get(workflows::list_run_targets),
        )
        .api_route(
            "/workflow-runs/{run_id}/replay",
            post(workflows::replay_run),
        )
}

/// Blueprints, contexts and reusable attributes.
fn blueprints_routes() -> ApiRouter<AppState> {
    ApiRouter::new()
        .api_route(
            "/blueprints",
            get(blueprints::list_record_blueprints).post(blueprints::create_blueprint),
        )
        .api_route("/blueprints/validate", post(blueprints::validate_blueprint))
        .api_route(
            "/reusable-attributes",
            get(reusable_attributes::list).post(reusable_attributes::create),
        )
        .api_route(
            "/reusable-attributes/validate",
            post(reusable_attributes::validate),
        )
        .api_route(
            "/reusable-attributes/{definition_id}/versions",
            post(reusable_attributes::create_revision),
        )
        .api_route(
            "/reusable-attributes/{definition_id}/versions/validate",
            post(reusable_attributes::validate_revision),
        )
        .api_route(
            "/reusable-attribute-revisions/{revision_id}/publish",
            post(reusable_attributes::publish_revision),
        )
        .api_route(
            "/reusable-attribute-groups",
            get(reusable_attributes::list_groups).post(reusable_attributes::create_group),
        )
        .api_route(
            "/reusable-attribute-groups/{group_id}",
            patch(reusable_attributes::update_group).delete(reusable_attributes::delete_group),
        )
        .api_route("/blueprints/catalogue", get(blueprints::list_blueprints))
        .api_route(
            "/blueprints/{blueprint_id}/versions",
            get(blueprints::list_blueprint_revisions).post(blueprints::create_blueprint_revision),
        )
        .api_route(
            "/blueprints/{blueprint_id}/versions/validate",
            post(blueprints::validate_blueprint_revision),
        )
        .api_route("/blueprints/{blueprint_id}", get(blueprints::get_blueprint))
        .api_route(
            "/blueprints/{blueprint_id}/archive",
            post(blueprints::archive_blueprint),
        )
        .api_route(
            "/blueprints/{blueprint_id}/restore",
            post(blueprints::restore_blueprint),
        )
        .api_route(
            "/blueprints/{blueprint_id}/versions/{version}",
            get(blueprints::get_blueprint_revision),
        )
        .api_route(
            "/blueprints/{blueprint_id}/versions/{version}/publish",
            post(blueprints::publish_blueprint_revision),
        )
        .api_route(
            "/blueprints/{blueprint_id}/versions/{version}/record-publications",
            post(blueprints::publish_blueprint_records),
        )
        .api_route(
            "/blueprints/{blueprint_id}/versions/{version}/record-publications/publish-all",
            post(blueprints::publish_blueprint_records_all_channels),
        )
        .api_route(
            "/blueprints/{blueprint_id}/migration-batches",
            get(blueprints::list_blueprint_migration_batches),
        )
        .api_route(
            "/blueprints/{blueprint_id}/versions/{version}/safe-migration-impact",
            get(blueprints::safe_blueprint_migration_impact),
        )
        .api_route(
            "/blueprints/{blueprint_id}/versions/{version}/safe-migration-batches",
            post(blueprints::start_safe_blueprint_migration_batch),
        )
        .api_route(
            "/blueprints/{blueprint_id}/sequences",
            get(blueprints::list_generated_sequences),
        )
        .api_route(
            "/blueprints/{blueprint_id}/sequences/{attribute_code}/advance",
            post(blueprints::advance_generated_sequence),
        )
        .api_route(
            "/blueprints/by-code/{code}",
            get(blueprints::get_blueprint_by_code),
        )
        .api_route(
            "/blueprints/by-code/{code}/versions/{version}",
            get(blueprints::get_blueprint_by_code_and_version),
        )
        .api_route(
            "/blueprints/by-code/{code}/incoming-relationships",
            get(blueprints::list_incoming_relationship_blueprints),
        )
        .api_route(
            "/contexts",
            get(contexts::list_contexts).post(contexts::create_context),
        )
        .api_route("/contexts/{code}", get(contexts::get_context))
        .api_route(
            "/contexts/id/{id}",
            put(contexts::update_context).delete(contexts::delete_context),
        )
        .api_route(
            "/blueprints/{blueprint_id}/file-attributes/{attribute_code}/staged-uploads",
            // Streams and limits each file itself, like record uploads.
            post(files::upload_staged)
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(axum::middleware::from_fn(
                    multipart_limit::limit_multipart_framing,
                )),
        )
}

/// Records and files.
fn records_routes() -> ApiRouter<AppState> {
    ApiRouter::new()
        .api_route(
            "/v1/records/{record_id}/export-status",
            get(extension_exports::record_export_status),
        )
        .api_route(
            "/v1/records/reusable-attributes",
            get(reusable_attributes::list_blueprint_filter_fields),
        )
        .api_route(
            "/v1/records/{record_id}/reusable-attributes",
            post(reusable_attributes::attach),
        )
        .api_route(
            "/v1/records/{record_id}/reusable-attribute-groups/{group_id}",
            post(reusable_attributes::attach_group),
        )
        .api_route(
            "/v1/records/search",
            post(record_reads::search_record_previews),
        )
        .api_route("/v1/records/export", post(record_imports::export))
        .api_route(
            "/v1/record-imports",
            get(record_imports::list)
                .post(record_imports::upload)
                .layer(axum::extract::DefaultBodyLimit::max(
                    crate::model::MAX_CSV_IMPORT_BYTES,
                )),
        )
        .api_route("/v1/record-imports/{import_id}", get(record_imports::get))
        .api_route("/v1/record-import-options", get(record_imports::options))
        .api_route(
            "/v1/record-imports/{import_id}/preview",
            post(record_imports::preview),
        )
        .api_route(
            "/v1/record-imports/{import_id}/start",
            post(record_imports::start),
        )
        .api_route(
            "/v1/record-imports/{import_id}/cancel",
            post(record_imports::cancel),
        )
        .api_route("/v1/records/labels", post(record_reads::record_labels))
        .api_route(
            "/v1/records/default-values",
            post(record_reads::default_values),
        )
        .api_route("/v1/records/form-assists", get(extension_form_assist::list))
        .api_route("/v1/records/form-assist", post(extension_form_assist::run))
        .api_route(
            "/v1/records/publications",
            post(record_reads::record_publications),
        )
        .api_route(
            "/v1/records/facets/relationship-tree/children",
            post(record_reads::relationship_tree_facet_children),
        )
        .api_route(
            "/v1/records/facets/system-tags",
            post(record_reads::system_tag_facet),
        )
        .api_route("/v1/records", post(records::create_record_form))
        .api_route("/v1/records/batch", post(records::apply_record_batch))
        .api_route(
            "/v1/records/{record_id}",
            get(records::get_record_form).put(records::update_record_form),
        )
        .api_route(
            "/v1/records/{record_id}/duplicate",
            post(records::duplicate_record),
        )
        .api_route(
            "/v1/records/{record_id}/duplicate/preview",
            get(records::duplicate_record_preview),
        )
        .api_route(
            "/v1/records/{record_id}/incoming-relationships",
            post(records::list_incoming_relationships),
        )
        .api_route(
            "/v1/records/{record_id}/publications",
            get(records::list_record_publications).post(records::publish_record),
        )
        .api_route(
            "/v1/records/{record_id}/publications/readiness",
            get(records::record_publication_readiness),
        )
        .api_route(
            "/v1/records/{record_id}/publications/unpublish",
            post(records::unpublish_record),
        )
        .api_route(
            "/v1/records/{record_id}/publications/publish-all",
            post(records::publish_record_all_channels),
        )
        .api_route(
            "/v1/records/{record_id}/blueprint-migration/preview",
            post(records::preview_record_migration),
        )
        .api_route(
            "/v1/records/{record_id}/blueprint-migration",
            post(records::migrate_record_to_latest),
        )
        .api_route(
            "/records/{record_id}/file-attributes/{attribute_code}/uploads",
            post(files::upload)
                .layer(axum::extract::DefaultBodyLimit::disable())
                .layer(axum::middleware::from_fn(
                    multipart_limit::limit_multipart_framing,
                )),
        )
        .api_route(
            "/records/{record_id}/file-attributes/{attribute_code}/references",
            put(files::update_references),
        )
        .api_route(
            "/v1/records/{record_id}/status-transitions",
            get(record_controls::status_transitions),
        )
        .api_route(
            "/v1/records/{record_id}/status-unlock",
            post(record_controls::unlock_status),
        )
        .api_route(
            "/v1/records/{record_id}/approvals",
            get(record_controls::approvals),
        )
        .api_route(
            "/v1/records/{record_id}/retention-holds",
            get(record_controls::record_holds),
        )
        .api_route(
            "/files/{file_id}/retention-holds",
            get(record_controls::file_holds).post(record_controls::place_hold),
        )
        .api_route(
            "/files/{file_id}/retention-holds/{hold_id}/release",
            post(record_controls::release_hold),
        )
        .api_route("/files/{file_id}", get(files::metadata))
        .api_route("/files/{file_id}/download", get(files::download_original))
        .api_route(
            "/files/{file_id}/variants/{kind}/download",
            get(files::download_variant),
        )
        .api_route(
            "/v1/records/{record_id}/comments",
            get(record_comments::list).post(record_comments::create),
        )
        .api_route(
            "/v1/records/{record_id}/comments/count",
            get(record_comments::count),
        )
        .api_route(
            "/v1/records/{record_id}/comments/{comment_id}",
            patch(record_comments::update).delete(record_comments::delete),
        )
        .api_route(
            "/v1/records/{record_id}/rule-findings",
            get(rules::record_findings),
        )
        .api_route(
            "/v1/records/{record_id}/rule-findings/count",
            get(rules::record_finding_count),
        )
        .api_route("/v1/records/{record_id}/rule-runs", get(rules::record_runs))
        .api_route("/v1/records/{record_id}/rules", get(rules::record_rules))
        .api_route(
            "/v1/records/{record_id}/movements",
            get(records::get_movement_ledger),
        )
        .api_route("/records", get(record_reads::list_previews))
        .api_route(
            "/records/{record_id}",
            get(record_reads::get_record).delete(records::delete_record),
        )
        .api_route(
            "/records/{record_id}/preview",
            get(record_reads::get_preview),
        )
        .api_route(
            "/records/{record_id}/events",
            get(record_events::stream_record_changes),
        )
        .api_route(
            "/records/{record_id}/resolved-preview",
            get(record_reads::get_resolved_preview),
        )
        .api_route(
            "/records/extension-field-notes",
            post(extension_field_notes::post),
        )
        .api_route(
            "/records/{record_id}/hierarchy",
            get(record_reads::get_record_hierarchy),
        )
        .api_route("/records/{record_id}/values", post(records::append_values))
        .api_route(
            "/records/{record_id}/changes",
            get(records::get_record_changes),
        )
        .api_route(
            "/records/{record_id}/values/history",
            get(records::get_value_history),
        )
        .api_route(
            "/records/{record_id}/values/history/{history_id}/restore",
            post(records::restore_value),
        )
        .api_route(
            "/records/{record_id}/relationships/replace",
            post(records::replace_relationships),
        )
        .api_route(
            "/records/{record_id}/relationships/remove",
            post(records::remove_relationships),
        )
        .api_route(
            "/records/{record_id}/values/current",
            get(records::get_current_values),
        )
}
