//! Builds the OpenAPI document and keeps `contracts/openapi.json` current.

use aide::openapi::{
    ApiKeyLocation, Info, OpenApi, Operation, Parameter, ParameterData, ParameterSchemaOrContent,
    PathStyle, ReferenceOr, SchemaObject, SecurityRequirement, SecurityScheme, Server, Tag,
};
use axum::http::Method;
use serde_json::Value;
use std::collections::BTreeMap;

mod conventions;
mod details;

use super::PATH_VALUE_SCHEMAS;
use super::prose::{self, OperationProse};
use crate::http::auth::is_public_route;

const TITLE: &str = "Attricat API";
/// Every route is mounted below this prefix.
const SERVER_URL: &str = "/api";
/// Operator routes live below this prefix and take the operator token.
const OPERATOR_PREFIX: &str = "/operator/";
const BEARER: &str = "bearer";
const OPERATOR_SCHEME: &str = "operator_token";
const OPERATOR_SCHEME_DESCRIPTION: &str =
    "The deployment's operator token, sent as `Authorization: Bearer …`.";
const TOKEN_SCHEME: &str = "personal_api_token";
const TOKEN_SCHEME_DESCRIPTION: &str = "A personal API token, sent as `Authorization: Bearer cat_pat_…`. The token decides the workspace.";
const SESSION_SCHEME: &str = "browser_session";
const SESSION_COOKIE: &str = "attricat_session";
const SESSION_SCHEME_DESCRIPTION: &str = "The HttpOnly session cookie `POST /auth/login` sets. Every request with it other than `GET`, `HEAD` and `OPTIONS` must also send `X-Attricat-Csrf` with the value of the readable `attricat_csrf` cookie.";
const CONTRACT: &str = "contracts/openapi.json";
const UPDATE_CONTRACTS: &str = "UPDATE_CONTRACTS";
/// Where the summaries and descriptions are written.
const OPERATIONS: &str = "crates/http/src/http/openapi/operations/*.md";

/// The description of every route of the member and operator APIs.
fn document() -> Value {
    aide::generate::extract_schemas(true);
    aide::generate::on_error(|error| panic!("OpenAPI generation failed: {error}"));
    let mut api = OpenApi {
        info: Info {
            title: TITLE.to_owned(),
            version: env!("CARGO_PKG_VERSION_MAJOR").to_owned(),
            ..Info::default()
        },
        servers: vec![Server {
            url: SERVER_URL.to_owned(),
            ..Server::default()
        }],
        ..OpenApi::default()
    };
    let _ = crate::http::routes::member_routes()
        .merge(crate::http::operator::documented_routes())
        .finish_api(&mut api);
    describe_operations(&mut api);
    let schemes = &mut api.components.get_or_insert_default().security_schemes;
    for (name, description) in [
        (TOKEN_SCHEME, TOKEN_SCHEME_DESCRIPTION),
        (OPERATOR_SCHEME, OPERATOR_SCHEME_DESCRIPTION),
    ] {
        schemes.insert(
            name.to_owned(),
            ReferenceOr::Item(SecurityScheme::Http {
                scheme: BEARER.to_owned(),
                bearer_format: None,
                description: Some(description.to_owned()),
                extensions: Default::default(),
            }),
        );
    }
    api.security = vec![requirement(TOKEN_SCHEME), requirement(SESSION_SCHEME)];
    let schemes = &mut api.components.get_or_insert_default().security_schemes;
    schemes.insert(
        SESSION_SCHEME.to_owned(),
        ReferenceOr::Item(SecurityScheme::ApiKey {
            location: ApiKeyLocation::Cookie,
            name: SESSION_COOKIE.to_owned(),
            description: Some(SESSION_SCHEME_DESCRIPTION.to_owned()),
            extensions: Default::default(),
        }),
    );
    let mut document = serde_json::to_value(&api).expect("the description serializes");
    open_any_value_schemas(&mut document, false);
    details::describe(&mut document);
    document
}

fn requirement(scheme: &str) -> SecurityRequirement {
    [(scheme.to_owned(), Vec::new())].into_iter().collect()
}

/// Names each operation's path values and gives it the area, summary and
/// description written for it, an identifier, and the credentials its
/// route implies. Every operation needs an entry in `operations/*.md`, and
/// every entry an operation.
fn describe_operations(api: &mut OpenApi) {
    let mut written: BTreeMap<(String, String), (String, OperationProse)> = BTreeMap::new();
    for area in prose::areas() {
        api.tags.push(Tag {
            name: area.name.clone(),
            description: Some(area.description),
            ..Tag::default()
        });
        for operation in area.operations {
            let route = (operation.method.clone(), operation.path.clone());
            let repeated = written.insert(route, (area.name.clone(), operation));
            if let Some((_, repeated)) = repeated {
                panic!("{} {} is described twice", repeated.method, repeated.path);
            }
        }
    }
    let Some(paths) = api.paths.as_mut() else {
        return;
    };
    for (path, item) in &mut paths.paths {
        let ReferenceOr::Item(item) = item else {
            continue;
        };
        let names = placeholders(path);
        let operations = [
            (Method::GET, &mut item.get),
            (Method::PUT, &mut item.put),
            (Method::POST, &mut item.post),
            (Method::DELETE, &mut item.delete),
            (Method::OPTIONS, &mut item.options),
            (Method::HEAD, &mut item.head),
            (Method::PATCH, &mut item.patch),
            (Method::TRACE, &mut item.trace),
        ];
        for (method, operation) in operations {
            let Some(operation) = operation else {
                continue;
            };
            name_operation_path_values(path, &names, operation);
            let (area, prose) = written
                .remove(&(method.as_str().to_owned(), path.clone()))
                .unwrap_or_else(|| panic!("{method} {path} has no entry in {OPERATIONS}"));
            operation.tags = vec![area];
            operation.summary = Some(prose.summary);
            operation.description = prose.description;
            operation
                .operation_id
                .get_or_insert_with(|| operation_id(&method, path));
            if path.starts_with(OPERATOR_PREFIX) {
                operation.security = vec![requirement(OPERATOR_SCHEME)];
            } else if is_public_route(path) {
                // An empty requirement: the route needs no credential.
                operation.security = vec![SecurityRequirement::default()];
            }
        }
    }
    let unknown: Vec<String> = written
        .keys()
        .map(|(method, path)| format!("{method} {path}"))
        .collect();
    assert!(
        unknown.is_empty(),
        "{OPERATIONS} describes routes that do not exist: {unknown:?}"
    );
}

/// A stable identifier from the method and path, such as
/// `get_records_record_id_comments`.
fn operation_id(method: &Method, path: &str) -> String {
    let mut id = method.as_str().to_ascii_lowercase();
    for segment in path.split('/').filter(|segment| !segment.is_empty()) {
        id.push('_');
        id.extend(
            segment
                .chars()
                .filter(|character| !matches!(character, '{' | '}' | '*'))
                .map(|character| if character == '-' { '_' } else { character }),
        );
    }
    id
}

/// Schemars writes "any JSON value" as the schema `true`. Documentation
/// tools read schemas as objects, so it becomes the equivalent `{}`.
fn open_any_value_schemas(value: &mut Value, is_schema: bool) {
    match value {
        Value::Bool(true) if is_schema => *value = Value::Object(Default::default()),
        Value::Object(members) => {
            for (key, member) in members {
                match key.as_str() {
                    "properties" | "schemas" | "$defs" | "patternProperties" => {
                        if let Value::Object(schemas) = member {
                            for schema in schemas.values_mut() {
                                open_any_value_schemas(schema, true);
                            }
                        }
                    }
                    "items" | "schema" | "additionalProperties" | "not" | "contains" => {
                        open_any_value_schemas(member, true);
                    }
                    "anyOf" | "oneOf" | "allOf" | "prefixItems" => {
                        if let Value::Array(schemas) = member {
                            for schema in schemas {
                                open_any_value_schemas(schema, true);
                            }
                        }
                    }
                    _ => open_any_value_schemas(member, false),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                open_any_value_schemas(item, false);
            }
        }
        _ => {}
    }
}

fn name_operation_path_values(path: &str, names: &[&str], operation: &mut Operation) {
    let Some(Value::Array(schemas)) = operation.extensions.shift_remove(PATH_VALUE_SCHEMAS) else {
        return;
    };
    assert_eq!(
        names.len(),
        schemas.len(),
        "{path}: the handler's path values do not match the route's placeholders"
    );
    for (name, schema) in names.iter().zip(schemas) {
        operation
            .parameters
            .push(ReferenceOr::Item(Parameter::Path {
                parameter_data: ParameterData {
                    name: (*name).to_owned(),
                    description: None,
                    required: true,
                    deprecated: None,
                    format: ParameterSchemaOrContent::Schema(SchemaObject {
                        json_schema: schema.try_into().expect("a path value schema"),
                        example: None,
                        external_docs: None,
                    }),
                    example: None,
                    examples: Default::default(),
                    explode: None,
                    extensions: Default::default(),
                },
                style: PathStyle::Simple,
            }));
    }
}

/// The names of a route's `{placeholder}` and `{*wildcard}` segments.
fn placeholders(path: &str) -> Vec<&str> {
    path.split('/')
        .filter_map(|segment| segment.strip_prefix('{')?.strip_suffix('}'))
        .map(|name| name.trim_start_matches('*'))
        .collect()
}

#[test]
fn openapi_follows_the_conventions() {
    let problems = conventions::problems(&document());
    assert!(
        problems.is_empty(),
        "routes depart from the API conventions:\n{}",
        problems.join("\n")
    );
}

#[test]
fn openapi_contract_is_current() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join(CONTRACT);
    let mut rendered = serde_json::to_string_pretty(&document()).unwrap();
    rendered.push('\n');
    if std::env::var_os(UPDATE_CONTRACTS).is_some() {
        std::fs::write(&path, rendered).unwrap();
        return;
    }
    assert!(
        std::fs::read_to_string(&path).unwrap_or_default() == rendered,
        "{CONTRACT} is stale; run `just contracts`"
    );
}
