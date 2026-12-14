use crate::support;
use support::*;

const DEFINITION: &str = r#"format_version: 1
code: task
name: Task
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: assignee
    value_type: string
    value_schema: '{"type":"string","x-attricat-principal":{"version":1,"kinds":["user","team"]}}'
  - code: owner
    value_type: string
    value_schema: '{"type":"string","x-attricat-principal":{"version":1,"kinds":["user"]}}'
"#;

async fn add_member(pool: &PgPool, email: &str, state: &str) -> Uuid {
    let user = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email, display_name) VALUES ($1, $2, 'Member')")
        .bind(user)
        .bind(email)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id, state) VALUES ($1, $2, $3, $4)",
    )
    .bind(Uuid::new_v4())
    .bind(bootstrap_workspace_id())
    .bind(user)
    .bind(state)
    .execute(pool)
    .await
    .unwrap();
    user
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn assignment_attributes_reference_members_and_teams(pool: PgPool) {
    let (base, _server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let owner: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let member = add_member(&pool, "member@example.test", "active").await;
    let former = add_member(&pool, "former@example.test", "inactive").await;

    // Teams: member managers create them from workspace members only.
    let teams = format!("{base}/workspace/teams");
    let invalid = client
        .post(&teams)
        .json(&json!({"code": "qa", "name": "QA", "member_user_ids": [Uuid::new_v4()]}))
        .send()
        .await
        .unwrap();
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let team: Value = client
        .post(&teams)
        .json(&json!({"code": "qa", "name": " Quality ", "member_user_ids": [owner]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(team["name"], "Quality");
    assert_eq!(team["member_user_ids"], json!([owner]));
    let team_id = team["id"].as_str().unwrap().to_owned();
    let duplicate = client
        .post(&teams)
        .json(&json!({"code": "qa", "name": "Again"}))
        .send()
        .await
        .unwrap();
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);
    let duplicate: Value = duplicate.json().await.unwrap();
    assert_eq!(duplicate["error"]["code"], "code_taken");
    assert_eq!(duplicate["error"]["details"]["resource"], "team");
    let empty: Value = client
        .post(&teams)
        .json(&json!({"code": "ops", "name": "Operations"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let renamed: Value = client
        .patch(format!("{teams}/{}", empty["id"].as_str().unwrap()))
        .json(&json!({"name": "Ops", "member_user_ids": [member]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(renamed["name"], "Ops");
    assert_eq!(renamed["member_user_ids"], json!([member]));

    let directory = get_json(&client, format!("{base}/directory")).await;
    let former_entry = directory["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|user| user["id"] == json!(former))
        .unwrap();
    assert_eq!(former_entry["active"], false);
    assert_eq!(directory["teams"].as_array().unwrap().len(), 2);

    // Every name links to a profile, including former members'.
    let profile = get_json(&client, format!("{base}/directory/users/{member}")).await;
    assert_eq!(profile["email"], "member@example.test");
    assert_eq!(profile["active"], true);
    assert_eq!(
        profile["teams"],
        json!([{"id": empty["id"], "code": "ops", "name": "Ops"}])
    );
    let former_profile = get_json(&client, format!("{base}/directory/users/{former}")).await;
    assert_eq!(former_profile["active"], false);
    assert_eq!(former_profile["avatar_file_id"], Value::Null);
    let stranger = client
        .get(format!("{base}/directory/users/{}", Uuid::new_v4()))
        .send()
        .await
        .unwrap();
    assert_eq!(stranger.status(), StatusCode::NOT_FOUND);

    create_blueprint(&client, &base, DEFINITION).await;
    let create = |values: Vec<Value>| post_record(&client, &base, "task", Value::from(values));
    for (code, value) in [
        ("assignee", format!("user:{}", Uuid::new_v4())),
        ("assignee", format!("user:{former}")),
        ("assignee", format!("team:{}", Uuid::new_v4())),
        ("assignee", "alice".to_owned()),
        ("owner", format!("team:{team_id}")),
    ] {
        let response = create(vec![scalar(code, value.clone())]).await;
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{code} = {value}"
        );
    }
    let mut ids = Vec::new();
    for (title, assignee) in [
        ("mine", format!("user:{owner}")),
        ("my team", format!("team:{team_id}")),
        ("theirs", format!("user:{member}")),
    ] {
        let record: Value = create(vec![
            scalar("title", title),
            scalar("assignee", assignee.clone()),
        ])
        .await
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
        ids.push(record["id"].as_str().unwrap().to_owned());
    }

    let search = |value: &str| {
        client
            .post(format!("{base}/v1/records/search"))
            .json(&json!({
                "blueprint": {"code": "task"},
                "filters": [{"field": "assignee", "operator": "eq", "value": value}],
            }))
            .send()
    };
    let found = |body: Value| {
        let mut ids: Vec<String> = body["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap().to_owned())
            .collect();
        ids.sort();
        ids
    };
    let mine: Value = search("@me")
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let mut expected = vec![ids[0].clone(), ids[1].clone()];
    expected.sort();
    assert_eq!(found(mine), expected);
    let exact: Value = search(&format!("user:{member}"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(found(exact), vec![ids[2].clone()]);

    // A deleted team stays readable on existing records, which can still be
    // edited, but cannot be newly assigned.
    assert_eq!(
        client
            .delete(format!("{teams}/{team_id}"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    let record_url = format!("{base}/v1/records/{}", ids[1]);
    let record: Value = client
        .get(&record_url)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let edited = client
        .put(&record_url)
        .json(&json!({
            "expected_updated_at": record["record"]["updated_at"],
            "values": [scalar("title", "renamed")],
        }))
        .send()
        .await
        .unwrap();
    assert!(
        edited.status().is_success(),
        "{}",
        edited.text().await.unwrap()
    );
    let reassigned = create(vec![scalar("assignee", format!("team:{team_id}"))]).await;
    assert_eq!(reassigned.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn reparenting_a_context_keeps_inherited_assignments_of_departed_members(pool: PgPool) {
    let (base, _server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let owner: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    let member = add_member(&pool, "leaver@example.test", "active").await;
    create_blueprint(&client, &base, DEFINITION).await;
    let create_context = |code: &str, parent: Value| {
        client
            .post(format!("{base}/contexts"))
            .json(&json!({"code": code, "data": {}, "parent_id": parent}))
            .send()
    };
    let default = json!("00000000-0000-4000-8000-000000000001");
    let polish: Value = create_context("assign-pl", default.clone())
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let moved: Value = create_context("assign-x", default)
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let mut local = scalar("assignee", format!("user:{member}"));
    local["context_id"] = polish["id"].clone();
    post_record(
        &client,
        &base,
        "task",
        json!([scalar("assignee", format!("user:{owner}")), local]),
    )
    .await
    .error_for_status()
    .unwrap();
    sqlx::query("UPDATE workspace_memberships SET state = 'inactive' WHERE user_id = $1")
        .bind(member)
        .execute(&pool)
        .await
        .unwrap();

    // The moved context now inherits the departed member's assignment.
    let reparented = client
        .put(format!(
            "{base}/contexts/id/{}",
            moved["id"].as_str().unwrap()
        ))
        .json(&json!({"parent_id": polish["id"], "data": {}}))
        .send()
        .await
        .unwrap();
    assert!(
        reparented.status().is_success(),
        "{}",
        reparented.text().await.unwrap()
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn assignment_definitions_are_validated(pool: PgPool) {
    let (base, _server) = start_server(pool).await;
    let client = authenticated_client();
    for (from, to) in [
        (r#""kinds":["user","team"]"#, r#""kinds":["group"]"#),
        (
            r#"{"type":"string","x-attricat-principal""#,
            r#"{"type":"string","enum":["a"],"x-attricat-principal""#,
        ),
        (
            "code: assignee\n    value_type: string",
            "code: assignee\n    value_type: json",
        ),
        (
            "code: owner\n    value_type: string",
            "code: owner\n    value_type: string\n    default_value: 'user:00000000-0000-4000-8000-000000000201'",
        ),
    ] {
        let definition = DEFINITION.replacen(from, to, 1);
        assert_ne!(definition, DEFINITION, "{from}");
        let response = client
            .post(format!("{base}/blueprints"))
            .json(&json!({"definition": definition}))
            .send()
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{to}: {}",
            response.text().await.unwrap()
        );
    }
}

/// The repository's `MAX_TEAMS`, which it does not re-export.
const MAX_TEAMS: i64 = 1000;

/// Concurrent creates near the limit cannot take a workspace past it.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn concurrent_team_creates_respect_the_limit(pool: PgPool) {
    sqlx::query(
        "INSERT INTO teams (id, workspace_id, code, name) SELECT gen_random_uuid(), $1, 'team_' || n, 'Team ' || n FROM generate_series(1, $2) AS n",
    )
    .bind(Uuid::parse_str(BOOTSTRAP_WORKSPACE_ID).unwrap())
    .bind(MAX_TEAMS - 1)
    .execute(&pool)
    .await
    .unwrap();
    let (base, _server) = start_server(pool.clone()).await;
    let client = authenticated_client();
    let creates = (0..8).map(|n| {
        client
            .post(format!("{base}/workspace/teams"))
            .json(&json!({"code": format!("late_{n}"), "name": "Late", "member_user_ids": []}))
            .send()
    });
    let created = futures_util::future::join_all(creates)
        .await
        .into_iter()
        .filter(|response| response.as_ref().unwrap().status().is_success())
        .count();
    assert_eq!(created, 1);
    let teams: i64 = sqlx::query_scalar("SELECT count(*) FROM teams WHERE deleted_at IS NULL")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(teams, MAX_TEAMS);
}
