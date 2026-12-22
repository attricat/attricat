//! The conventions every route follows, checked against the description so
//! a new route cannot quietly depart from them. They are written down in
//! `docs/backend-architecture.md` under "API conventions".

use serde_json::Value;

const JSON: &str = "application/json";
const ANONYMOUS_ID: &str = "{id}";
const CURSOR: &str = "cursor";
const NEXT_CURSOR: &str = "next_cursor";
const ITEMS: &str = "items";
const GET: &str = "get";
const METHODS: [&str; 5] = [GET, "put", "post", "delete", "patch"];
/// Paging parameters the API used before every list took `cursor`.
const RETIRED_PAGING: [&str; 5] = ["offset", "before_time", "before_id", "after", "page"];

/// Bodies whose shape an extension or a versioned layout document decides,
/// so the description cannot give them a schema.
const FREE_FORM: [(&str, &str); 3] = [
    (
        "post",
        "/extensions/{extension_id}/{contribution_id}/command",
    ),
    (
        "post",
        "/extensions/{extension_id}/exports/{export_id}/preview",
    ),
    (GET, "/workspace/extension-layout"),
];

/// Every departure from the conventions, as `METHOD /path: what is wrong`.
pub(super) fn problems(document: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    let paths = document["paths"].as_object().expect("paths");
    for (path, item) in paths {
        for segment in path.split('/') {
            if segment == ANONYMOUS_ID {
                problems.push(format!("{path}: name the ID after its resource"));
            }
            if is_version(segment) {
                problems.push(format!("{path}: paths carry no version"));
            }
        }
        for method in METHODS {
            let operation = &item[method];
            if !operation.is_object() {
                continue;
            }
            let route = format!("{} {path}", method.to_uppercase());
            let query = query_parameters(operation);
            for retired in RETIRED_PAGING {
                if query.contains(&retired) {
                    problems.push(format!("{route}: page with `cursor`, not `{retired}`"));
                }
            }
            let Some(body) = success_body(document, operation) else {
                continue;
            };
            if body["type"] == "array" {
                problems.push(format!("{route}: answer a list as {{\"items\": [...]}}"));
            }
            let free_form = FREE_FORM.contains(&(method, path.as_str()));
            if body.as_object().is_some_and(serde_json::Map::is_empty) && !free_form {
                problems.push(format!("{route}: give the response a typed body"));
            }
            let pages = !body["properties"][NEXT_CURSOR].is_null();
            // A search posts its page in the body, so only `GET` lists are
            // held to the query parameter.
            if method == GET && pages != query.contains(&CURSOR) {
                problems.push(format!(
                    "{route}: a paged list takes `cursor` and answers `next_cursor`"
                ));
            }
            if pages && body["properties"][ITEMS].is_null() {
                problems.push(format!("{route}: a page holds its rows in `items`"));
            }
        }
    }
    let schemas = document["components"]["schemas"]
        .as_object()
        .expect("schemas");
    for name in schemas.keys() {
        let stem = name.trim_end_matches(|character: char| character.is_ascii_digit());
        if stem != name && schemas.contains_key(stem) {
            problems.push(format!(
                "schema {name}: two types are named {stem}; rename one with `#[schemars(rename)]`"
            ));
        }
    }
    problems
}

fn is_version(segment: &str) -> bool {
    segment.strip_prefix('v').is_some_and(|number| {
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn query_parameters(operation: &Value) -> Vec<&str> {
    operation["parameters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|parameter| parameter["in"] == "query")
        .filter_map(|parameter| parameter["name"].as_str())
        .collect()
}

/// The schema of the operation's first JSON success response, with a
/// reference followed to the schema it names.
fn success_body<'a>(document: &'a Value, operation: &'a Value) -> Option<&'a Value> {
    let (_, response) = operation["responses"]
        .as_object()?
        .iter()
        .find(|(status, _)| status.starts_with('2'))?;
    let mut schema = response["content"][JSON].get("schema")?;
    while let Some(reference) = schema["$ref"].as_str() {
        schema = &document["components"]["schemas"][reference.rsplit('/').next()?];
    }
    Some(schema)
}
