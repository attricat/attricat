//! The area, summary and description of each operation, written by hand in
//! `operations/*.md`: one file per area, whose `# ` heading names the area
//! and whose `## METHOD /path` headings each start an operation. The first
//! paragraph below a heading is the summary; the rest is the description.

/// The areas in the order the reference lists them.
const AREAS: &[&str] = &[
    include_str!("operations/blueprints.md"),
    include_str!("operations/records.md"),
    include_str!("operations/search.md"),
    include_str!("operations/files.md"),
    include_str!("operations/contexts.md"),
    include_str!("operations/rules.md"),
    include_str!("operations/workflows.md"),
    include_str!("operations/agents.md"),
    include_str!("operations/notifications.md"),
    include_str!("operations/translations.md"),
    include_str!("operations/extensions.md"),
    include_str!("operations/extension_work.md"),
    include_str!("operations/solution_packs.md"),
    include_str!("operations/sign_in.md"),
    include_str!("operations/workspace.md"),
    include_str!("operations/operations.md"),
    include_str!("operations/web_app.md"),
    include_str!("operations/operator.md"),
];
const AREA_HEADING: &str = "# ";
const OPERATION_HEADING: &str = "## ";
const CODE_FENCE: &str = "```";
const PARAGRAPH_BREAK: &str = "\n\n";

/// A group of operations, which becomes an OpenAPI tag.
pub(super) struct Area {
    pub(super) name: String,
    pub(super) description: String,
    pub(super) operations: Vec<OperationProse>,
}

pub(super) struct OperationProse {
    pub(super) method: String,
    pub(super) path: String,
    pub(super) summary: String,
    pub(super) description: Option<String>,
}

pub(super) fn areas() -> Vec<Area> {
    AREAS.iter().map(|source| area(source)).collect()
}

fn area(source: &str) -> Area {
    let mut sections = sections(source).into_iter();
    let (heading, description) = sections.next().expect("an area file has a heading");
    let name = heading
        .strip_prefix(AREA_HEADING)
        .unwrap_or_else(|| panic!("an area file starts with its `# ` heading, not {heading:?}"));
    assert!(
        !description.is_empty(),
        "{name}: the area has no description"
    );
    Area {
        name: name.to_owned(),
        description,
        operations: sections
            .map(|(heading, body)| operation(&heading, &body))
            .collect(),
    }
}

fn operation(heading: &str, body: &str) -> OperationProse {
    let route = heading
        .strip_prefix(OPERATION_HEADING)
        .expect("sections after the first start at an operation heading");
    let (method, path) = route
        .split_once(' ')
        .unwrap_or_else(|| panic!("{route:?} is not `METHOD /path`"));
    let (summary, description) = match body.split_once(PARAGRAPH_BREAK) {
        Some((summary, description)) => (summary, Some(description.to_owned())),
        None => (body, None),
    };
    assert!(
        !summary.is_empty() && !summary.contains('\n'),
        "{route}: the first paragraph is a one-line summary"
    );
    OperationProse {
        method: method.to_owned(),
        path: path.to_owned(),
        summary: summary.to_owned(),
        description,
    }
}

/// Splits a file at its headings into `(heading, trimmed body)` pairs,
/// leaving lines inside code fences alone.
fn sections(source: &str) -> Vec<(String, String)> {
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut in_code = false;
    for line in source.lines() {
        if line.starts_with(CODE_FENCE) {
            in_code = !in_code;
        }
        let is_heading =
            !in_code && (line.starts_with(AREA_HEADING) || line.starts_with(OPERATION_HEADING));
        if is_heading {
            sections.push((line.to_owned(), String::new()));
        } else if let Some((_, body)) = sections.last_mut() {
            body.push_str(line);
            body.push('\n');
        } else {
            assert!(line.is_empty(), "text before the area heading: {line:?}");
        }
    }
    for (_, body) in &mut sections {
        *body = body.trim().to_owned();
    }
    sections
}
