use crate::support;

use api::permissions::Permission;

use support::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn attricat_routes_distinguish_missing_identity_from_missing_permission(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;

    let unauthenticated = Client::new()
        .get(format!("{base_url}/blueprints"))
        .send()
        .await
        .unwrap();
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        unauthenticated.json::<Value>().await.unwrap()["error"]["code"],
        "unauthenticated"
    );

    let unknown_principal = Client::new()
        .get(format!("{base_url}/blueprints"))
        .header("x-attricat-user-id", Uuid::new_v4().to_string())
        .header("x-attricat-workspace-id", BOOTSTRAP_WORKSPACE_ID)
        .send()
        .await
        .unwrap();
    assert_eq!(unknown_principal.status(), StatusCode::UNAUTHORIZED);

    let wrong_workspace = Client::new()
        .get(format!("{base_url}/blueprints"))
        .header("x-attricat-user-id", BOOTSTRAP_OWNER_ID)
        .header("x-attricat-workspace-id", Uuid::new_v4().to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(wrong_workspace.status(), StatusCode::FORBIDDEN);

    let viewer_id = Uuid::new_v4();
    let membership_id = Uuid::new_v4();
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'viewer-auth@example.test')")
        .bind(viewer_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership_id)
    .bind(workspace_id)
    .bind(viewer_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, '00000000-0000-4000-8000-000000000104', 'workspace', $2)")
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .bind(membership_id)
        .execute(&pool)
        .await
        .unwrap();

    let forbidden = Client::new()
        .post(format!("{base_url}/blueprints"))
        .header("x-attricat-user-id", viewer_id.to_string())
        .header("x-attricat-workspace-id", workspace_id.to_string())
        .json(&json!({ "definition": "kind: record\ncode: forbidden" }))
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        forbidden.json::<Value>().await.unwrap()["error"]["code"],
        "forbidden"
    );

    let health = Client::new()
        .get(format!("{base_url}/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn context_subtree_grants_allow_descendants_but_not_siblings(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let root = owner
        .post(format!("{base_url}/contexts"))
        .json(&json!({ "code": "scoped-root", "data": {}, "parent_id": "00000000-0000-4000-8000-000000000001" }))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let child = owner
        .post(format!("{base_url}/contexts"))
        .json(&json!({ "code": "scoped-child", "data": {}, "parent_id": root["id"] }))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let grandchild = owner
        .post(format!("{base_url}/contexts"))
        .json(&json!({ "code": "scoped-grandchild", "data": {}, "parent_id": child["id"] }))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let sibling = owner
        .post(format!("{base_url}/contexts"))
        .json(&json!({ "code": "scoped-sibling", "data": {}, "parent_id": "00000000-0000-4000-8000-000000000001" }))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();

    let editor_id = Uuid::new_v4();
    let membership_id = Uuid::new_v4();
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'scoped-editor@example.test')")
        .bind(editor_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership_id)
    .bind(workspace_id)
    .bind(editor_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, '00000000-0000-4000-8000-000000000103', 'context_subtree', $4)")
        .bind(Uuid::new_v4()).bind(workspace_id).bind(membership_id).bind(child["id"].as_str().unwrap().parse::<Uuid>().unwrap()).execute(&pool).await.unwrap();

    let editor = Client::builder()
        .default_headers({
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert(
                "x-attricat-user-id",
                reqwest::header::HeaderValue::from_str(&editor_id.to_string()).unwrap(),
            );
            headers.insert(
                "x-attricat-workspace-id",
                reqwest::header::HeaderValue::from_static(BOOTSTRAP_WORKSPACE_ID),
            );
            headers
        })
        .build()
        .unwrap();
    assert_eq!(
        editor
            .get(format!("{base_url}/contexts/by-code/scoped-child"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        editor
            .get(format!("{base_url}/contexts/by-code/scoped-grandchild"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        editor
            .get(format!("{base_url}/contexts/by-code/scoped-root"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        editor
            .get(format!("{base_url}/contexts/by-code/scoped-sibling"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let contexts = editor
        .get(format!("{base_url}/contexts"))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(contexts["items"].as_array().unwrap().len(), 2);
    assert!(contexts.to_string().contains("scoped-child"));
    assert!(contexts.to_string().contains("scoped-grandchild"));
    assert!(sibling["id"].is_string() && grandchild["id"].is_string());
    server.abort();
}

/// Session capability flags come from one batched query; it must agree with
/// the per-permission `is_authorized` check for every permission and for
/// every principal shape, including scoped-only grants and inactive members.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn batched_workspace_permissions_match_per_permission_checks(pool: PgPool) {
    // Starting the server bootstraps the workspace owner.
    let (_, server) = start_server(pool.clone()).await;
    let repository = api::repository::AttricatRepository::system(pool.clone());
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let permissions: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT permission_code FROM role_permissions")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(!permissions.is_empty());
    let permissions = permissions
        .iter()
        .map(|code| {
            code.parse::<Permission>()
                .expect("seeded permissions are known")
        })
        .collect::<Vec<_>>();

    let mut principals = vec![BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap()];
    for (email, scope, state) in [
        ("editor@example.test", "workspace", "active"),
        ("context-only@example.test", "context_subtree", "active"),
        ("inactive@example.test", "workspace", "inactive"),
    ] {
        let user_id = Uuid::new_v4();
        let membership_id = Uuid::new_v4();
        sqlx::query("INSERT INTO users (id, email) VALUES ($1, $2)")
            .bind(user_id)
            .bind(email)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO workspace_memberships (id, workspace_id, user_id, state) VALUES ($1, $2, $3, $4)")
            .bind(membership_id)
            .bind(workspace_id)
            .bind(user_id)
            .bind(state)
            .execute(&pool)
            .await
            .unwrap();
        let target = if scope == "workspace" {
            workspace_id
        } else {
            "00000000-0000-4000-8000-000000000001".parse().unwrap()
        };
        sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, '00000000-0000-4000-8000-000000000103', $4, $5)")
            .bind(Uuid::new_v4())
            .bind(workspace_id)
            .bind(membership_id)
            .bind(scope)
            .bind(target)
            .execute(&pool)
            .await
            .unwrap();
        principals.push(user_id);
    }

    let mut granted_counts = Vec::new();
    for user_id in principals {
        let batched = repository
            .workspace_permissions(user_id, workspace_id, &permissions)
            .await
            .unwrap();
        for &permission in &permissions {
            let expected = repository
                .is_authorized(user_id, workspace_id, permission, None, None)
                .await
                .unwrap();
            assert_eq!(
                batched.contains(permission.as_str()),
                expected,
                "{user_id} {permission}"
            );
        }
        granted_counts.push(batched.len());
    }
    // Owner and workspace editor hold permissions; scoped-only and inactive
    // members hold none workspace-wide.
    assert!(
        granted_counts[0] > 0 && granted_counts[1] > 0,
        "{granted_counts:?}"
    );
    assert_eq!(&granted_counts[2..], &[0, 0]);
    server.abort();
}

/// Agent lists authorize record-bound items in one batched query; it must
/// accept exactly the IDs the per-target `is_authorized` check accepts.
#[sqlx::test(migrator = "api::MIGRATOR")]
async fn batched_record_authorization_matches_per_target_checks(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let definition = |code: &str| {
        format!(
            "format_version: 1\ncode: '{code}'\nname: '{code}'\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [name]\nattributes:\n  - code: name\n    value_type: string\n"
        )
    };
    let blueprint_a = create_blueprint(&owner, &base_url, &definition("batch_a")).await;
    let blueprint_b = create_blueprint(&owner, &base_url, &definition("batch_b")).await;
    let id = |value: &Value| value.as_str().unwrap().parse::<Uuid>().unwrap();
    let record_a = id(&create_record(&owner, &base_url, &blueprint_a).await["id"]);
    let record_b = id(&create_record(&owner, &base_url, &blueprint_b).await["id"]);
    let missing = Uuid::new_v4();
    let requested = [record_a, record_b, missing];

    let repository = api::repository::AttricatRepository::system(pool.clone());
    let workspace_id = BOOTSTRAP_WORKSPACE_ID.parse::<Uuid>().unwrap();
    let mut principals = vec![BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap()];
    for (email, scope, target, state) in [
        ("record-grant@example.test", "record", record_a, "active"),
        (
            "family-grant@example.test",
            "blueprint_family",
            id(&blueprint_b["blueprint"]["id"]),
            "active",
        ),
        (
            "context-grant@example.test",
            "context_subtree",
            "00000000-0000-4000-8000-000000000001".parse().unwrap(),
            "active",
        ),
        (
            "inactive-grant@example.test",
            "workspace",
            workspace_id,
            "inactive",
        ),
    ] {
        let user_id = Uuid::new_v4();
        let membership_id = Uuid::new_v4();
        sqlx::query("INSERT INTO users (id, email) VALUES ($1, $2)")
            .bind(user_id)
            .bind(email)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO workspace_memberships (id, workspace_id, user_id, state) VALUES ($1, $2, $3, $4)")
            .bind(membership_id)
            .bind(workspace_id)
            .bind(user_id)
            .bind(state)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, '00000000-0000-4000-8000-000000000103', $4, $5)")
            .bind(Uuid::new_v4())
            .bind(workspace_id)
            .bind(membership_id)
            .bind(scope)
            .bind(target)
            .execute(&pool)
            .await
            .unwrap();
        principals.push(user_id);
    }

    let mut accepted = Vec::new();
    for user_id in principals {
        let batched = repository
            .authorized_record_ids(user_id, workspace_id, Permission::RecordsRead, &requested)
            .await
            .unwrap();
        for record_id in requested {
            let expected = repository
                .is_authorized(
                    user_id,
                    workspace_id,
                    Permission::RecordsRead,
                    Some(record_id),
                    None,
                )
                .await
                .unwrap();
            assert_eq!(
                batched.contains(&record_id),
                expected,
                "{user_id} {record_id}"
            );
        }
        accepted.push(batched);
    }
    // Workspace grants accept every ID; scoped grants only their own record.
    assert_eq!(accepted[0].len(), 3);
    assert_eq!(accepted[1], [record_a].into());
    assert_eq!(accepted[2], [record_b].into());
    assert!(accepted[3].is_empty() && accepted[4].is_empty());
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn system_health_reports_the_running_build_to_signed_in_users(pool: PgPool) {
    let (base_url, server) = start_server(pool).await;

    let anonymous = Client::new()
        .get(format!("{base_url}/system/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

    let response = authenticated_client()
        .get(format!("{base_url}/system/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["build"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(body["build"]["branch"], env!("ATTRICAT_BUILD_BRANCH"));
    assert_eq!(body["build"]["commit"], env!("ATTRICAT_BUILD_COMMIT"));
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn explore_navigation_lists_only_readable_published_entries(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let definition = |code: &str| {
        format!(
            "format_version: 1\ncode: '{code}'\nname: 'Name of {code}'\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n"
        )
    };
    let alpha = create_blueprint(&owner, &base_url, &definition("nav_alpha")).await;
    create_blueprint(&owner, &base_url, &definition("nav_beta")).await;
    create_blueprint(&owner, &base_url, &definition("nav_gamma")).await;
    let response = owner
        .put(format!("{base_url}/workspace/navigation"))
        .json(&json!({ "explore_navigation": [
            { "blueprint_code": "nav_alpha", "section": "Sales" },
            { "blueprint_code": "nav_gamma" },
            { "blueprint_code": "nav_beta", "visible_to_role_codes": ["owner"], "section": "Sales" }
        ], "sections": ["Empty", "Sales"] }))
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success(), "{}", response.status());
    let configured = owner
        .get(format!("{base_url}/workspace/navigation"))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    // Sections persist in their own order, even without shortcuts.
    assert_eq!(configured["sections"], json!(["Empty", "Sales"]));
    assert_eq!(configured["explore_navigation"][0]["section"], "Sales");
    assert_eq!(configured["explore_navigation"][1].get("section"), None);
    let sidebar = owner
        .get(format!("{base_url}/workspace/navigation/sidebar"))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(sidebar["items"][0].get("section"), None);
    assert_eq!(sidebar["items"][2]["section"], "Sales");
    // Invalid, duplicate and undeclared sections are rejected.
    for (section, sections) in [
        (json!(""), json!([""])),
        (json!(" Sales"), json!([" Sales"])),
        (
            json!("x".repeat(api::repository::MAX_EXPLORE_NAVIGATION_SECTION_CHARS + 1)),
            json!(["x".repeat(api::repository::MAX_EXPLORE_NAVIGATION_SECTION_CHARS + 1)]),
        ),
        (json!("Sales"), json!(["Sales", "Sales"])),
        (json!("Sales"), json!([])),
    ] {
        let response = owner
            .put(format!("{base_url}/workspace/navigation"))
            .json(&json!({ "explore_navigation": [
                { "blueprint_code": "nav_alpha", "section": section }
            ], "sections": sections }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            response.json::<Value>().await.unwrap()["error"]["code"],
            "invalid_input"
        );
    }

    // A member whose only read grant is the alpha blueprint family.
    let workspace_id: Uuid = BOOTSTRAP_WORKSPACE_ID.parse().unwrap();
    let member_id = Uuid::new_v4();
    let membership_id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'nav-member@example.test')")
        .bind(member_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership_id)
    .bind(workspace_id)
    .bind(member_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, '00000000-0000-4000-8000-000000000104', 'blueprint_family', $4)")
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .bind(membership_id)
        .bind(alpha["blueprint"]["id"].as_str().unwrap().parse::<Uuid>().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let repository = api::repository::AttricatRepository::new(pool.clone(), workspace_id);
    let codes = |items: Vec<api::repository::ExploreNavigationItem>| {
        items
            .into_iter()
            .map(|item| (item.blueprint_code, item.blueprint_name))
            .collect::<Vec<_>>()
    };
    let owner_id: Uuid = BOOTSTRAP_OWNER_ID.parse().unwrap();
    assert_eq!(
        codes(
            repository
                .list_explore_navigation(owner_id, workspace_id)
                .await
                .unwrap()
        ),
        vec![
            ("nav_gamma".to_owned(), "Name of nav_gamma".to_owned()),
            ("nav_alpha".to_owned(), "Name of nav_alpha".to_owned()),
            ("nav_beta".to_owned(), "Name of nav_beta".to_owned()),
        ]
    );
    assert_eq!(
        codes(
            repository
                .list_explore_navigation(member_id, workspace_id)
                .await
                .unwrap()
        ),
        vec![("nav_alpha".to_owned(), "Name of nav_alpha".to_owned())]
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn access_checks_report_scoped_grants_per_target(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let definition = |code: &str| {
        format!(
            "format_version: 1\ncode: '{code}'\nname: '{code}'\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n"
        )
    };
    let granted_blueprint =
        create_blueprint(&owner, &base_url, &definition("access_granted")).await;
    let other_blueprint = create_blueprint(&owner, &base_url, &definition("access_other")).await;
    let granted_record = create_record(&owner, &base_url, &granted_blueprint).await;
    let other_record = create_record(&owner, &base_url, &other_blueprint).await;
    let context = |code: &str, parent: &str| {
        let owner = owner.clone();
        let base_url = base_url.clone();
        let body = json!({ "code": code, "data": {}, "parent_id": parent });
        async move {
            owner
                .post(format!("{base_url}/contexts"))
                .json(&body)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()
        }
    };
    let default_context = "00000000-0000-4000-8000-000000000001";
    let root = context("access-root", default_context).await;
    let child = context("access-child", root["id"].as_str().unwrap()).await;
    let sibling = context("access-sibling", default_context).await;
    let id = |value: &Value| value["id"].as_str().unwrap().parse::<Uuid>().unwrap();
    let blueprint_id = |value: &Value| {
        value["blueprint"]["id"]
            .as_str()
            .unwrap()
            .parse::<Uuid>()
            .unwrap()
    };

    let (editor, membership) = add_workspace_user(&pool).await;
    grant_role(
        &pool,
        membership,
        EDITOR_ROLE_ID,
        GrantScope::BlueprintFamily(blueprint_id(&granted_blueprint)),
    )
    .await;
    grant_role(
        &pool,
        membership,
        EDITOR_ROLE_ID,
        GrantScope::ContextSubtree(id(&root)),
    )
    .await;
    let editor = client_for(editor);
    let check = |client: &Client, permission: &str, kind: &str, ids: Vec<Uuid>| {
        let request = client
            .post(format!("{base_url}/auth/access"))
            .json(&json!({ "permission": permission, "kind": kind, "ids": ids }));
        async move { request.send().await.unwrap() }
    };
    let granted = |response: reqwest::Response| async move {
        assert_eq!(response.status(), StatusCode::OK);
        response.json::<Value>().await.unwrap()["granted"].clone()
    };

    let blueprints = vec![
        blueprint_id(&other_blueprint),
        blueprint_id(&granted_blueprint),
        blueprint_id(&granted_blueprint),
    ];
    assert_eq!(
        granted(check(&editor, "blueprints.write", "blueprint", blueprints.clone()).await).await,
        json!([blueprint_id(&granted_blueprint)])
    );
    assert_eq!(
        granted(check(&owner, "blueprints.write", "blueprint", blueprints).await).await,
        json!([
            blueprint_id(&other_blueprint),
            blueprint_id(&granted_blueprint)
        ])
    );
    assert_eq!(
        granted(
            check(
                &editor,
                "records.write",
                "record",
                vec![id(&granted_record), id(&other_record)]
            )
            .await
        )
        .await,
        json!([id(&granted_record)])
    );
    assert_eq!(
        granted(
            check(
                &editor,
                "contexts.write",
                "context",
                vec![id(&child), id(&sibling), id(&root)]
            )
            .await
        )
        .await,
        json!([id(&child), id(&root)])
    );
    // The check reports the same answer the guarded route gives.
    assert_eq!(
        editor
            .put(format!("{base_url}/contexts/{}", id(&sibling)))
            .json(&json!({ "code": "access-sibling", "data": {} }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert!(
        check(
            &editor,
            "members.manage",
            "record",
            vec![id(&granted_record)]
        )
        .await
        .status()
        .is_client_error()
    );
    assert!(
        check(
            &editor,
            "records.write",
            "record",
            vec![Uuid::new_v4(); 501]
        )
        .await
        .status()
        .is_client_error()
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn linking_a_record_needs_read_access_to_the_target(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let definition = |code: &str| {
        format!(
            "format_version: 1\ncode: {code}\nname: {code}\nkind: record\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\nattributes:\n  - code: title\n    value_type: string\n  - code: related\n    value_type: relationship\n    cardinality: many\n"
        )
    };
    let writable = create_blueprint(&owner, &base_url, &definition("link_writable")).await;
    let hidden = create_blueprint(&owner, &base_url, &definition("link_hidden")).await;
    let source = create_record(&owner, &base_url, &writable).await;
    let visible_target = create_record(&owner, &base_url, &writable).await;
    let hidden_target = create_record(&owner, &base_url, &hidden).await;
    let (user, membership) = add_workspace_user(&pool).await;
    grant_role(
        &pool,
        membership,
        EDITOR_ROLE_ID,
        GrantScope::BlueprintFamily(
            writable["blueprint"]["id"]
                .as_str()
                .unwrap()
                .parse()
                .unwrap(),
        ),
    )
    .await;
    let editor = client_for(user);
    let link = |client: &Client, targets: Value| {
        client
            .post(format!(
                "{base_url}/records/{}/relationships/replace",
                source["id"].as_str().unwrap()
            ))
            .json(&json!({ "relationships": [{ "attribute_code": "related", "target_record_ids": targets }] }))
            .send()
    };

    let refused = link(&editor, json!([hidden_target["id"]])).await.unwrap();
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    assert!(
        link(&editor, json!([visible_target["id"]]))
            .await
            .unwrap()
            .status()
            .is_success()
    );

    // A link the editor can't see survives their saving the same set with it.
    assert!(
        link(&owner, json!([visible_target["id"], hidden_target["id"]]))
            .await
            .unwrap()
            .status()
            .is_success()
    );
    assert!(
        link(&editor, json!([visible_target["id"], hidden_target["id"]]))
            .await
            .unwrap()
            .status()
            .is_success()
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn moving_a_context_needs_access_to_its_destination(pool: PgPool) {
    let (base_url, server) = start_server(pool.clone()).await;
    let owner = authenticated_client();
    let context = |code: &str| {
        let request = owner
            .post(format!("{base_url}/contexts"))
            .json(&json!({ "code": code, "data": {} }));
        async move { request.send().await.unwrap().json::<Value>().await.unwrap() }
    };
    let granted = context("move-granted").await;
    let inside = context("move-inside").await;
    let other = context("move-other").await;
    let id = |value: &Value| value["id"].as_str().unwrap().parse::<Uuid>().unwrap();
    let (user, membership) = add_workspace_user(&pool).await;
    for scope in [id(&granted), id(&inside)] {
        grant_role(
            &pool,
            membership,
            EDITOR_ROLE_ID,
            GrantScope::ContextSubtree(scope),
        )
        .await;
    }
    let editor = client_for(user);
    let move_to = |parent: &Value| {
        editor
            .put(format!(
                "{base_url}/contexts/{}",
                inside["id"].as_str().unwrap()
            ))
            .json(&json!({ "parent_id": parent["id"], "data": {} }))
            .send()
    };

    assert_eq!(
        move_to(&other).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(move_to(&granted).await.unwrap().status(), StatusCode::OK);
    // Editing a context in place needs no access to its parent's siblings.
    assert_eq!(move_to(&granted).await.unwrap().status(), StatusCode::OK);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn migrations_give_up_waiting_for_a_lock(pool: PgPool) {
    let options = api::migration_connect_options((*pool.connect_options()).clone());
    let migration_pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    let timeout: String = sqlx::query_scalar("SHOW lock_timeout")
        .fetch_one(&migration_pool)
        .await
        .unwrap();
    assert_eq!(timeout, "15s");
}
