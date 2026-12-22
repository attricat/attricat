//! Erasing an account: by the person, from their own session, and by the
//! operator on their behalf.

use crate::support;

use api::{
    account::{Password, hash_password},
    repository::erased_account_email,
};
use reqwest::header::SET_COOKIE;
use support::*;

const PASSWORD: &str = "correct horse battery staple";
const OWNER_EMAIL: &str = "api-test-owner@example.test";
const MEMBER_EMAIL: &str = "leaving-member@example.test";
const OWNER_ROLE_ID: &str = "00000000-0000-4000-8000-000000000101";
const EDITOR_ROLE_ID: &str = "00000000-0000-4000-8000-000000000103";
const ERASE_ROUTE: &str = "/auth/account/delete";
const OPERATOR_ERASE_ROUTE: &str = "/operator/accounts/erase";

/// A signed-in browser: its cookie header and CSRF token.
struct Browser {
    cookie: String,
    csrf: String,
}

impl Browser {
    async fn sign_in(base_url: &str, email: &str) -> Self {
        let response = Self::try_sign_in(base_url, email).await;
        assert_eq!(response.status(), StatusCode::OK);
        let cookies: Vec<String> = response
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .map(|value| {
                value
                    .to_str()
                    .unwrap()
                    .split(';')
                    .next()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        Self {
            csrf: cookies[1].split_once('=').unwrap().1.to_owned(),
            cookie: format!("{}; {}", cookies[0], cookies[1]),
        }
    }

    async fn try_sign_in(base_url: &str, email: &str) -> reqwest::Response {
        Client::new()
            .post(format!("{base_url}/auth/login"))
            .json(&json!({
                "login_identifier": "default.local",
                "email": email,
                "password": PASSWORD,
            }))
            .send()
            .await
            .unwrap()
    }

    async fn get(&self, url: String) -> reqwest::Response {
        Client::new()
            .get(url)
            .header("cookie", &self.cookie)
            .send()
            .await
            .unwrap()
    }

    async fn delete_account(&self, base_url: &str, body: Value) -> reqwest::Response {
        Client::new()
            .post(format!("{base_url}{ERASE_ROUTE}"))
            .header("cookie", &self.cookie)
            .header("x-attricat-csrf", &self.csrf)
            .json(&body)
            .send()
            .await
            .unwrap()
    }
}

async fn error(response: reqwest::Response) -> (StatusCode, Value) {
    let status = response.status();
    (
        status,
        response.json::<Value>().await.unwrap()["error"].take(),
    )
}

async fn give_password(pool: &PgPool, user_id: Uuid) {
    let hash = hash_password(&Password::new(PASSWORD)).unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2)")
        .bind(user_id)
        .bind(hash.as_phc())
        .execute(pool)
        .await
        .unwrap();
}

/// Adds a second person to the bootstrap workspace as an editor, with a
/// display name, a password, a notification and a private saved search.
async fn add_member(pool: &PgPool) -> Uuid {
    let (user_id, membership_id) = (Uuid::new_v4(), Uuid::new_v4());
    let workspace_id = bootstrap_workspace_id();
    sqlx::query("INSERT INTO users (id, email, display_name, time_zone) VALUES ($1, $2, 'Leaving Member', 'Europe/Warsaw')")
        .bind(user_id)
        .bind(MEMBER_EMAIL)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership_id)
    .bind(workspace_id)
    .bind(user_id)
    .execute(pool)
    .await
    .unwrap();
    grant(pool, membership_id, EDITOR_ROLE_ID).await;
    give_password(pool, user_id).await;
    sqlx::query("INSERT INTO user_notifications (id, workspace_id, recipient_user_id, kind, title) VALUES ($1, $2, $3, 'test.notice', 'For the member only')")
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .bind(user_id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO saved_views (id, workspace_id, owner_user_id, kind, name, visibility, state, state_hash) VALUES ($1, $2, $3, 'explorer_search', 'Mine', 'private', '{}', 'hash')")
        .bind(Uuid::new_v4())
        .bind(workspace_id)
        .bind(user_id)
        .execute(pool)
        .await
        .unwrap();
    user_id
}

async fn grant(pool: &PgPool, membership_id: Uuid, role_id: &str) {
    sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, $4::uuid, 'workspace', $2)")
        .bind(Uuid::new_v4())
        .bind(bootstrap_workspace_id())
        .bind(membership_id)
        .bind(role_id)
        .execute(pool)
        .await
        .unwrap();
}

async fn count(pool: &PgPool, sql: &'static str, user_id: Uuid) -> i64 {
    sqlx::query_scalar(sql)
        .bind(user_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// What must be true of an account once it is erased, however it was.
async fn assert_erased(pool: &PgPool, user_id: Uuid) {
    let (email, display_name, state, time_zone, erased): (
        String,
        Option<String>,
        String,
        Option<String>,
        bool,
    ) = sqlx::query_as(
        "SELECT email, display_name, state, time_zone, erased_at IS NOT NULL FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(email, erased_account_email(user_id));
    assert_eq!((display_name, time_zone), (None, None));
    assert_eq!(state, "inactive");
    assert!(erased);
    for (what, sql) in [
        (
            "password",
            "SELECT count(*) FROM local_password_credentials WHERE user_id = $1",
        ),
        (
            "sessions",
            "SELECT count(*) FROM browser_sessions WHERE user_id = $1",
        ),
        (
            "active memberships",
            "SELECT count(*) FROM workspace_memberships WHERE user_id = $1 AND state = 'active'",
        ),
        (
            "role grants",
            "SELECT count(*) FROM role_grants g JOIN workspace_memberships m ON m.id = g.membership_id WHERE m.user_id = $1",
        ),
        (
            "notifications",
            "SELECT count(*) FROM user_notifications WHERE recipient_user_id = $1",
        ),
        (
            "private saved searches",
            "SELECT count(*) FROM saved_views WHERE owner_user_id = $1 AND deleted_at IS NULL",
        ),
    ] {
        assert_eq!(count(pool, sql, user_id).await, 0, "{what} remain");
    }
    // The membership row stays, so earlier work still names somebody.
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM workspace_memberships WHERE user_id = $1",
            user_id
        )
        .await,
        1
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_member_deletes_their_own_account(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let member_id = add_member(&pool).await;
    give_password(&pool, bootstrap_owner_id()).await;
    let member = Browser::sign_in(&base_url, MEMBER_EMAIL).await;
    let elsewhere = Browser::sign_in(&base_url, MEMBER_EMAIL).await;

    // The session alone is not enough: the password is proved again.
    for body in [json!({}), json!({ "current_password": "not my password" })] {
        let (status, error) = error(member.delete_account(&base_url, body).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(error["code"], "current_password_incorrect");
    }
    assert_eq!(
        member
            .get(format!("{base_url}/auth/session"))
            .await
            .status(),
        StatusCode::OK
    );

    let deleted = member
        .delete_account(&base_url, json!({ "current_password": PASSWORD }))
        .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    // The response signs this browser out.
    assert_eq!(deleted.headers().get_all(SET_COOKIE).iter().count(), 2);
    for browser in [&member, &elsewhere] {
        assert_eq!(
            browser
                .get(format!("{base_url}/auth/session"))
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    assert_erased(&pool, member_id).await;
    assert_eq!(
        Browser::try_sign_in(&base_url, MEMBER_EMAIL).await.status(),
        StatusCode::UNAUTHORIZED
    );

    let (actor, metadata): (Option<Uuid>, Value) = sqlx::query_as(
        "SELECT actor_user_id, metadata FROM audit_events WHERE action = 'auth.account_delete' AND workspace_id = $1",
    )
    .bind(bootstrap_workspace_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(actor, Some(member_id));
    assert_eq!(metadata, json!({}));

    // Administrators no longer see the account among the members, while the
    // directory still resolves it for what it was assigned or wrote.
    let owner = Browser::sign_in(&base_url, OWNER_EMAIL).await;
    let members: Value = owner
        .get(format!("{base_url}/workspace/members"))
        .await
        .json()
        .await
        .unwrap();
    let emails: Vec<&str> = members["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["email"].as_str().unwrap())
        .collect();
    assert_eq!(emails, [OWNER_EMAIL]);
    let profile: Value = owner
        .get(format!("{base_url}/directory/users/{member_id}"))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(profile["email"], erased_account_email(member_id));
    assert_eq!(profile["display_name"], Value::Null);
    assert_eq!(profile["active"], false);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_only_owner_cannot_delete_their_account(pool: PgPool) {
    let (base_url, server) = start_session_server(pool.clone()).await;
    let member_id = add_member(&pool).await;
    give_password(&pool, bootstrap_owner_id()).await;
    let owner = Browser::sign_in(&base_url, OWNER_EMAIL).await;

    let (status, refused) = error(
        owner
            .delete_account(&base_url, json!({ "current_password": PASSWORD }))
            .await,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "account_sole_owner");
    let workspace_name: String = sqlx::query_scalar("SELECT name FROM workspaces WHERE id = $1")
        .bind(bootstrap_workspace_id())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        refused["details"],
        json!({
            "workspaces": [{ "id": bootstrap_workspace_id(), "name": workspace_name, "has_billing_contact": false }],
            "workspace_names": workspace_name,
        })
    );
    assert_eq!(
        owner.get(format!("{base_url}/auth/session")).await.status(),
        StatusCode::OK
    );

    // With a second owner the workspace keeps someone to manage it.
    let membership_id: Uuid =
        sqlx::query_scalar("SELECT id FROM workspace_memberships WHERE user_id = $1")
            .bind(member_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    grant(&pool, membership_id, OWNER_ROLE_ID).await;
    assert_eq!(
        owner
            .delete_account(&base_url, json!({ "current_password": PASSWORD }))
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_erased(&pool, bootstrap_owner_id()).await;
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_operator_erases_an_account_by_email(pool: PgPool) {
    let mail = std::sync::Arc::new(TestMailDelivery::default());
    let (base_url, server) =
        start_configured_session_server(pool.clone(), mail, with_operator_token).await;
    let member_id = add_member(&pool).await;
    // An invitation still waiting for the address must not reach whoever
    // holds it next.
    sqlx::query("INSERT INTO workspace_invitations (id, workspace_id, invitee_email, inviter_user_id, role_id, scope_type, scope_target_id, token_digest, expires_at) VALUES ($1, $2, $3, $4, $5::uuid, 'workspace', $2, $6, clock_timestamp() + interval '1 day')")
        .bind(Uuid::new_v4())
        .bind(bootstrap_workspace_id())
        .bind(MEMBER_EMAIL)
        .bind(bootstrap_owner_id())
        .bind(EDITOR_ROLE_ID)
        .bind(vec![7_u8; 32])
        .execute(&pool)
        .await
        .unwrap();
    let erase = |email: &'static str| {
        operator_request(
            reqwest::Method::POST,
            format!("{base_url}{OPERATOR_ERASE_ROUTE}"),
        )
        .json(&json!({ "email": email }))
        .send()
    };

    // Members cannot reach the operator API.
    let member = Browser::sign_in(&base_url, MEMBER_EMAIL).await;
    assert_eq!(
        Client::new()
            .post(format!("{base_url}{OPERATOR_ERASE_ROUTE}"))
            .header("cookie", &member.cookie)
            .header("x-attricat-csrf", &member.csrf)
            .json(&json!({ "email": MEMBER_EMAIL }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    let (status, refused) = error(erase(OWNER_EMAIL).await.unwrap()).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "account_sole_owner");
    assert_eq!(
        erase("nobody@example.test").await.unwrap().status(),
        StatusCode::NOT_FOUND
    );

    let erased = erase(MEMBER_EMAIL).await.unwrap();
    assert_eq!(erased.status(), StatusCode::OK);
    assert_eq!(
        erased.json::<Value>().await.unwrap(),
        json!({ "billing_contact_workspaces": [] })
    );
    assert_erased(&pool, member_id).await;
    assert_eq!(
        member
            .get(format!("{base_url}/auth/session"))
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let (actor, metadata): (Option<Uuid>, Value) = sqlx::query_as(
        "SELECT actor_user_id, metadata FROM audit_events WHERE action = 'auth.account_delete' AND workspace_id = $1",
    )
    .bind(bootstrap_workspace_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(actor, None);
    assert_eq!(metadata, json!({ "actor": "operator" }));
    let (invitee, revoked): (String, bool) = sqlx::query_as(
        "SELECT invitee_email, revoked_at IS NOT NULL FROM workspace_invitations WHERE workspace_id = $1",
    )
    .bind(bootstrap_workspace_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((invitee, revoked), (erased_account_email(member_id), true));

    // The address belongs to nobody now, so a repeat finds no account.
    assert_eq!(
        erase(MEMBER_EMAIL).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_billing_contact_cannot_delete_their_account(pool: PgPool) {
    let mail = std::sync::Arc::new(TestMailDelivery::default());
    let (base_url, server) =
        start_configured_session_server(pool.clone(), mail, with_operator_token).await;
    let member_id = add_member(&pool).await;
    let workspace_id = bootstrap_workspace_id();
    let name_contact = |email: Value| {
        operator_request(
            reqwest::Method::PUT,
            format!("{base_url}/operator/workspaces/{workspace_id}/billing-contact"),
        )
        .json(&json!({ "email": email }))
        .send()
    };
    let named = name_contact(json!(" Leaving-Member@example.test "))
        .await
        .unwrap();
    assert_eq!(named.status(), StatusCode::OK);
    let workspace: Value = named.json().await.unwrap();
    assert_eq!(workspace["billing_contact_email"], MEMBER_EMAIL);
    // Leaving the field out names nobody by accident, so it is refused.
    assert_eq!(
        operator_request(
            reqwest::Method::PUT,
            format!("{base_url}/operator/workspaces/{workspace_id}/billing-contact"),
        )
        .json(&json!({}))
        .send()
        .await
        .unwrap()
        .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    // The audit log outlives the contact, so it does not name them.
    let metadata: Value = sqlx::query_scalar(
        "SELECT metadata FROM audit_events WHERE action = 'workspace.billing_contact.update' AND workspace_id = $1",
    )
    .bind(workspace_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(metadata, json!({ "actor": "operator", "named": true }));

    let member = Browser::sign_in(&base_url, MEMBER_EMAIL).await;
    let (status, refused) = error(
        member
            .delete_account(&base_url, json!({ "current_password": PASSWORD }))
            .await,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "account_billing_contact");
    let workspace_name: String = sqlx::query_scalar("SELECT name FROM workspaces WHERE id = $1")
        .bind(workspace_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        refused["details"],
        json!({
            "workspaces": [{ "id": workspace_id, "name": workspace_name }],
            "workspace_names": workspace_name,
        })
    );
    assert_eq!(
        member
            .get(format!("{base_url}/auth/session"))
            .await
            .status(),
        StatusCode::OK
    );

    // Once billing is in someone else's name, the account can go.
    let handed_over = name_contact(json!(OWNER_EMAIL)).await.unwrap();
    assert_eq!(handed_over.status(), StatusCode::OK);
    assert_eq!(
        member
            .delete_account(&base_url, json!({ "current_password": PASSWORD }))
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_erased(&pool, member_id).await;
    let cleared = name_contact(Value::Null).await.unwrap();
    assert_eq!(
        cleared.json::<Value>().await.unwrap()["billing_contact_email"],
        Value::Null
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn the_operator_erases_a_billing_contact_and_learns_which_workspaces_it_billed(pool: PgPool) {
    let mail = std::sync::Arc::new(TestMailDelivery::default());
    let (base_url, server) =
        start_configured_session_server(pool.clone(), mail, with_operator_token).await;
    let member_id = add_member(&pool).await;
    let workspace_id = bootstrap_workspace_id();
    // The workspace was created for the member, who also pays for it.
    sqlx::query("UPDATE workspaces SET billing_contact_email = $2, bootstrap_owner_email = $2 WHERE id = $1")
        .bind(workspace_id)
        .bind(MEMBER_EMAIL)
        .execute(&pool)
        .await
        .unwrap();

    let erased = operator_request(
        reqwest::Method::POST,
        format!("{base_url}{OPERATOR_ERASE_ROUTE}"),
    )
    .json(&json!({ "email": MEMBER_EMAIL }))
    .send()
    .await
    .unwrap();
    assert_eq!(erased.status(), StatusCode::OK);
    let workspace_name: String = sqlx::query_scalar("SELECT name FROM workspaces WHERE id = $1")
        .bind(workspace_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        erased.json::<Value>().await.unwrap(),
        json!({ "billing_contact_workspaces": [{ "id": workspace_id, "name": workspace_name }] })
    );
    assert_erased(&pool, member_id).await;
    // Billing is the operator's to settle, so the contact stays until they
    // change it; the address the workspace was created for is forgotten.
    let (billing_contact, created_for): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT billing_contact_email, bootstrap_owner_email FROM workspaces WHERE id = $1",
    )
    .bind(workspace_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(billing_contact.as_deref(), Some(MEMBER_EMAIL));
    assert_eq!(created_for, None);
    server.abort();
}
