//! Links to pages of the web app, so the agent can send the user to the page
//! it describes instead of writing an address it guessed.

use super::*;

/// A page of the web app the agent may link to. Records and saved searches
/// have their own link tools.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum AppPage {
    /// One blueprint, optionally on one of its tabs.
    Blueprint,
    /// One published or draft revision of a blueprint.
    BlueprintRevision,
    Blueprints,
    Contexts,
    DataHealth,
    Rules,
    RuleFindings,
    RuleRuns,
    Workflows,
    Extensions,
    ExtensionFailures,
    BackgroundProcessing,
    AuditLog,
    WorkspaceMembers,
    AgentSettings,
    Explore,
    Inbox,
}

impl AppPage {
    /// Every page's code, as the tool's parameter lists them.
    pub(super) const CODES: [&'static str; 17] = [
        "blueprint",
        "blueprint_revision",
        "blueprints",
        "contexts",
        "data_health",
        "rules",
        "rule_findings",
        "rule_runs",
        "workflows",
        "extensions",
        "extension_failures",
        "background_processing",
        "audit_log",
        "workspace_members",
        "agent_settings",
        "explore",
        "inbox",
    ];

    /// The path of a page that needs no ID.
    fn fixed_path(self) -> Option<&'static str> {
        Some(match self {
            Self::Blueprint | Self::BlueprintRevision => return None,
            Self::Blueprints => "/manage/blueprints",
            Self::Contexts => "/manage/contexts",
            Self::DataHealth => "/manage/data-health",
            Self::Rules => "/manage/rules",
            Self::RuleFindings => "/manage/rules/findings",
            Self::RuleRuns => "/manage/rules/runs",
            Self::Workflows => "/manage/workflows",
            Self::Extensions => "/manage/extensions",
            Self::ExtensionFailures => "/manage/extensions/failures",
            Self::BackgroundProcessing => "/manage/background-processing",
            Self::AuditLog => "/manage/audit-log",
            Self::WorkspaceMembers => "/manage/workspace/members",
            Self::AgentSettings => "/manage/workspace/agent",
            Self::Explore => "/explore",
            Self::Inbox => "/inbox",
        })
    }

    /// The permission that reading the page's subject takes. Pages without a
    /// subject reveal nothing, and the page itself checks access when opened.
    pub(super) fn permission(self) -> Permission {
        match self {
            Self::Blueprint | Self::BlueprintRevision => Permission::BlueprintsRead,
            _ => Permission::RecordsRead,
        }
    }
}

/// A tab of the blueprint page.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum BlueprintTab {
    Metadata,
    RevisionHistory,
    CompareDefinitions,
    /// Migration batches, and where a user starts one.
    Migrations,
}

impl BlueprintTab {
    pub(super) const CODES: [&'static str; 4] = [
        "metadata",
        "revision_history",
        "compare_definitions",
        "migrations",
    ];

    /// The tab's name in the page address.
    fn search_value(self) -> &'static str {
        match self {
            Self::Metadata => "metadata",
            Self::RevisionHistory => "revisionHistory",
            Self::CompareDefinitions => "compareDefinitions",
            Self::Migrations => "migrations",
        }
    }
}

/// The page of a blueprint's migration batches.
pub(super) fn blueprint_migrations_path(blueprint_id: Uuid) -> String {
    blueprint_path(blueprint_id, Some(BlueprintTab::Migrations))
}

fn blueprint_path(blueprint_id: Uuid, tab: Option<BlueprintTab>) -> String {
    match tab {
        Some(tab) => format!(
            "/manage/blueprints/{blueprint_id}?tab={}",
            tab.search_value()
        ),
        None => format!("/manage/blueprints/{blueprint_id}"),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AppLinkInput {
    pub(super) page: AppPage,
    blueprint_id: Option<Uuid>,
    version: Option<i64>,
    tab: Option<BlueprintTab>,
}

pub(super) fn decode_app_link(arguments: &Value) -> Result<AppLinkInput, ToolError> {
    decode(arguments.clone())
}

pub(super) async fn get_app_link(
    repository: &AttricatRepository,
    arguments: Value,
) -> Result<Value, ToolError> {
    let input: AppLinkInput = decode(arguments)?;
    let required_blueprint = || {
        input
            .blueprint_id
            .ok_or_else(|| ToolError::InvalidArguments("blueprint_id is required".into()))
    };
    let url = match input.page {
        AppPage::Blueprint => {
            let blueprint_id = required_blueprint()?;
            repository
                .get_current_blueprint(blueprint_id)
                .await?
                .ok_or(RepositoryError::NotFound("blueprint"))?;
            blueprint_path(blueprint_id, input.tab)
        }
        AppPage::BlueprintRevision => {
            let blueprint_id = required_blueprint()?;
            let version = input
                .version
                .ok_or_else(|| ToolError::InvalidArguments("version is required".into()))?;
            repository
                .get_blueprint_revision(blueprint_id, version)
                .await?
                .ok_or(RepositoryError::NotFound("blueprint version"))?;
            format!("/manage/blueprints/{blueprint_id}/revisions/{version}")
        }
        page => page
            .fixed_path()
            .expect("pages without an ID have a fixed path")
            .to_owned(),
    };
    Ok(json!({"url": url}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_code_decodes_and_fixed_pages_have_a_path() {
        for code in AppPage::CODES {
            let page: AppPage = serde_json::from_value(json!(code)).unwrap();
            assert_eq!(
                page.fixed_path().is_some(),
                !matches!(page, AppPage::Blueprint | AppPage::BlueprintRevision),
                "{code}"
            );
        }
        for code in BlueprintTab::CODES {
            serde_json::from_value::<BlueprintTab>(json!(code)).unwrap();
        }
    }

    #[test]
    fn links_a_blueprint_tab_by_the_name_the_page_reads() {
        let id = Uuid::nil();
        assert_eq!(
            blueprint_migrations_path(id),
            format!("/manage/blueprints/{id}?tab=migrations")
        );
        assert_eq!(
            blueprint_path(id, Some(BlueprintTab::RevisionHistory)),
            format!("/manage/blueprints/{id}?tab=revisionHistory")
        );
    }
}
