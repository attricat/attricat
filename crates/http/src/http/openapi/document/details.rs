//! What the handler signatures cannot say about an operation: the media
//! type of a raw upload, a second success status, request headers, and what
//! each path value and undocumented query parameter is.

use serde_json::{Map, Value, json};

const ZSTD: &str = "application/zstd";
const CSV: &str = "text/csv";
const MULTIPART: &str = "multipart/form-data";
const SUCCESS_STATUS_CLASS: char = '2';

/// Routes that read their body as bytes, with the media types they accept.
const RAW_BODIES: &[(&str, &str, &[&str])] = &[
    ("post", "/extensions/sideload", &[ZSTD]),
    (
        "post",
        "/extensions/{extension_id}/upgrade-archive",
        &[ZSTD],
    ),
    ("post", "/solution-packs/inspect", &[ZSTD]),
    ("post", "/solution-packs/plans", &[ZSTD, MULTIPART]),
    ("post", "/record-imports", &[CSV]),
];

/// Routes that read their body only to refuse one.
const EMPTY_BODIES: &[(&str, &str)] = &[
    (
        "post",
        "/solution-packs/applications/{application_id}/abandon",
    ),
    (
        "post",
        "/solution-packs/applications/{application_id}/checks",
    ),
    (
        "post",
        "/operator/workspaces/{workspace_id}/solution-pack-installs/{install_id}/abandon",
    ),
];

/// A second success status with the same body, and when it is the answer.
const ALSO_ANSWERS: &[(&str, &str, &str, &str)] = &[
    (
        "put",
        "/operator/workspaces/{workspace_id}",
        "200",
        "An identical earlier request already created the workspace.",
    ),
    (
        "post",
        "/operator/workspaces/{workspace_id}/solution-pack-installs",
        "200",
        "An identical earlier request already started the install.",
    ),
    (
        "post",
        "/workspace/exports",
        "200",
        "An export is already running; it is returned instead of a new one.",
    ),
    (
        "post",
        "/operator/workspaces/{workspace_id}/exports",
        "200",
        "An export is already running; it is returned instead of a new one.",
    ),
];

const RANGE: (&str, &str) = (
    "Range",
    "One byte range, to download part of the content or resume a download.",
);
const LAST_EVENT_ID: (&str, &str) = (
    "Last-Event-ID",
    "The ID of the last event received, to continue the stream after it.",
);

/// Request headers an operation reads.
const REQUEST_HEADERS: &[(&str, &str, (&str, &str))] = &[
    ("get", "/files/{file_id}/download", RANGE),
    (
        "get",
        "/workspace/exports/{workspace_export_id}/download",
        RANGE,
    ),
    (
        "get",
        "/operator/workspaces/{workspace_id}/exports/{workspace_export_id}/download",
        RANGE,
    ),
    ("get", "/agent/runs/{run_id}/events", LAST_EVENT_ID),
];

/// Path values that are not the ID of the resource they are named after.
const PATH_VALUES: &[(&str, &str)] = &[
    ("code", "The code of the resource."),
    ("version", "The revision number."),
    ("attribute_code", "The code of the attribute."),
    (
        "extension_id",
        "The extension's ID, as its manifest states it.",
    ),
    (
        "contribution_id",
        "The ID of one of the extension's contributions.",
    ),
    ("connection", "The name of the extension's connection."),
    ("endpoint", "The name of the webhook endpoint."),
    ("export_id", "The ID of one of the extension's exports."),
    (
        "host_permission_id",
        "The ID of one of the extension's host permissions.",
    ),
    ("grant_kind", "The kind of permission the grant is for."),
    ("name", "The name of the secret."),
    ("kind", "The variant: `thumbnail` or `display`."),
    ("owner", "The owner of the extension's repository."),
    ("repository", "The name of the extension's repository."),
    ("pack_id", "The solution pack's ID."),
    ("scope_type", "The kind of resource a grant is scoped to."),
    ("token", "The secret in the link, which is the credential."),
    ("user_code", "The code the command-line login shows."),
];
/// Query parameters whose struct field carries no doc comment, as
/// `(name, path prefix, description)`; the first entry that matches wins,
/// and an empty prefix matches every route.
const QUERY_PARAMETERS: &[(&str, &str, &str)] = &[
    (
        "action_category",
        "",
        "Only events of this action category.",
    ),
    ("actor_user_id", "", "Only events this user caused."),
    ("agent_run_id", "", "Only events of this agent run."),
    (
        "agent_tool_call_id",
        "",
        "Only events of this agent tool call.",
    ),
    ("blueprint", "", "The code of the blueprint."),
    ("blueprint_id", "", "The ID of the blueprint."),
    (
        "blueprint_publication",
        "",
        "`draft` or `publish`: whether the plan publishes the blueprints it creates.",
    ),
    (
        "blueprint_version",
        "",
        "The revision number of the blueprint.",
    ),
    ("code", "", "The authorization code the provider issued."),
    ("connection", "", "Only mappings of this connection."),
    (
        "context",
        "",
        "The context that tells entries with the same key apart.",
    ),
    ("context_id", "", "The ID of the context."),
    (
        "conversation_id",
        "",
        "Only approvals of this conversation.",
    ),
    ("cursor", "", "The `next_cursor` of the previous page."),
    (
        "error",
        "",
        "The error the provider reported instead of a code.",
    ),
    (
        "executor_type",
        "",
        "Only events a `human` or an `agent` caused.",
    ),
    (
        "expected_updated_at",
        "",
        "Fail with `stale_record` if the record changed after this time.",
    ),
    ("extension_id", "", "Only runs of this extension."),
    ("field", "", "The code of the relationship to follow."),
    ("file_name", "", "The name of the uploaded file."),
    ("include_drafts", "", "Also list draft revisions."),
    (
        "include_sample_data",
        "",
        "Also install the pack's sample data.",
    ),
    ("iss", "", "The issuer the provider identifies itself as."),
    ("key", "", "The key of the entry."),
    ("language", "", "The language code, such as `pl`."),
    ("limit", "", "How many items to return."),
    (
        "mode",
        "",
        "`replace` also deletes the entries the file leaves out.",
    ),
    ("occurred_after", "", "Only events at or after this time."),
    ("occurred_before", "", "Only events at or before this time."),
    (
        "plural_category",
        "",
        "The plural category of the entry, such as `other`.",
    ),
    ("prefix", "", "The prefix of the codes the pack creates."),
    ("q", "", "Text to search for."),
    ("record_id", "", "Only items about this record."),
    (
        "related_from",
        "",
        "The record whose relationship targets are listed.",
    ),
    ("relationship", "", "The code of the relationship."),
    (
        "relationship_depth",
        "",
        "How many relationship hops the preview follows.",
    ),
    (
        "relationship_limit",
        "",
        "How many related records the preview includes for each relationship.",
    ),
    ("revision", "", "The revision of the comment you read."),
    ("rule_id", "", "Only items of this rule."),
    (
        "scope",
        "/agent/",
        "`all` also lists conversations about records.",
    ),
    (
        "scope",
        "/extension-runs/",
        "`own` addresses only runs you started.",
    ),
    (
        "scope",
        "/rule-runs",
        "`all_records` for runs over every record, `record` for runs that checked one.",
    ),
    (
        "separator",
        "",
        "The column separator: `,` (the default), `;` or a tab.",
    ),
    (
        "severity",
        "",
        "Only findings of this severity: `info`, `warning`, `error` or `critical`.",
    ),
    (
        "stale_after_days",
        "",
        "After how many days without a change a value counts as stale.",
    ),
    (
        "state",
        "/rule-findings",
        "Only findings in this state: `open`, `acknowledged` or `resolved`.",
    ),
    (
        "state",
        "",
        "The single-use state the authorization started with.",
    ),
    ("status", "", "Only mappings with this export status."),
    (
        "target_type",
        "",
        "Only events about this kind of resource.",
    ),
    ("unread_only", "", "Leave out notifications already read."),
    ("workflow_id", "", "Only runs of this workflow."),
];
const ID_SUFFIX: &str = "_id";

pub(super) fn describe(document: &mut Value) {
    for (method, path, media_types) in RAW_BODIES {
        let content: Map<String, Value> = media_types
            .iter()
            .map(|media_type| {
                let schema = json!({"schema": {"type": "string", "format": "binary"}});
                ((*media_type).to_owned(), schema)
            })
            .collect();
        operation(document, method, path)["requestBody"] =
            json!({"required": true, "content": content});
    }
    for (method, path) in EMPTY_BODIES {
        let removed = operation(document, method, path)
            .as_object_mut()
            .and_then(|operation| operation.remove("requestBody"));
        assert!(removed.is_some(), "{method} {path} describes no body");
    }
    for (method, path, status, description) in ALSO_ANSWERS {
        let responses = &mut operation(document, method, path)["responses"];
        let mut response = responses
            .as_object()
            .and_then(|responses| {
                responses
                    .iter()
                    .find(|(status, _)| status.starts_with(SUCCESS_STATUS_CLASS))
            })
            .map(|(_, response)| response.clone())
            .unwrap_or_else(|| panic!("{method} {path} has no success response"));
        response["description"] = json!(description);
        responses[status] = response;
    }
    for (method, path, (name, description)) in REQUEST_HEADERS {
        let parameters = &mut operation(document, method, path)["parameters"];
        if parameters.is_null() {
            *parameters = json!([]);
        }
        parameters.as_array_mut().expect("parameters").push(json!({
            "in": "header",
            "name": name,
            "description": description,
            "schema": {"type": "string"},
        }));
    }
    describe_parameters(document);
}

fn operation<'a>(document: &'a mut Value, method: &str, path: &str) -> &'a mut Value {
    let operation = &mut document["paths"][path][method];
    assert!(operation.is_object(), "{method} {path} is not a route");
    operation
}

fn describe_parameters(document: &mut Value) {
    let paths = document["paths"].as_object_mut().expect("paths");
    for (path, item) in paths {
        for operation in item.as_object_mut().into_iter().flat_map(Map::values_mut) {
            let Some(parameters) = operation
                .get_mut("parameters")
                .and_then(Value::as_array_mut)
            else {
                continue;
            };
            for parameter in parameters {
                if !parameter["description"].is_null() {
                    continue;
                }
                let name = parameter["name"].as_str().expect("a name").to_owned();
                let description = match parameter["in"].as_str() {
                    Some("path") => path_value(&name),
                    Some("query") => query_parameter(&name, path),
                    _ => continue,
                };
                parameter["description"] = json!(description);
            }
        }
    }
}

fn query_parameter(name: &str, path: &str) -> String {
    QUERY_PARAMETERS
        .iter()
        .find(|(known, prefix, _)| *known == name && path.starts_with(prefix))
        .map(|(_, _, description)| (*description).to_owned())
        .unwrap_or_else(|| {
            panic!("{path}: give the query parameter `{name}` a doc comment on its field")
        })
}

fn path_value(name: &str) -> String {
    if let Some((_, description)) = PATH_VALUES.iter().find(|(known, _)| *known == name) {
        return (*description).to_owned();
    }
    let resource = name
        .strip_suffix(ID_SUFFIX)
        .unwrap_or_else(|| panic!("the path value `{name}` has no description in PATH_VALUES"));
    format!("The ID of the {}.", resource.replace('_', " "))
}
