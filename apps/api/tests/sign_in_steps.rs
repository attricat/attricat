//! Password sign-in without a workspace identifier, two-step login, workspace
//! switching and the throttling that must not lock legitimate people out.

use crate::support;
use std::collections::BTreeMap;

use api::{
    account::{Password, hash_password},
    constants::{
        CLIENT_LOGIN_FAILURES_PER_WINDOW, LOGIN_ATTEMPTS_PER_WINDOW, TWO_STEP_FAILURES_PER_SIGN_IN,
    },
    repository::{AttricatRepository, totp_code_for, use_two_step_credential_key},
};
use chrono::{Duration, Utc};
use reqwest::{Response, header::SET_COOKIE};
use support::*;

const PASSWORD: &str = "Correct-horse-battery-7-staple!";
const OWNER_EMAIL: &str = "api-test-owner@example.test";
const CLIENT_HEADER: &str = "x-forwarded-for";

async fn start(pool: &PgPool) -> (String, JoinHandle<()>) {
    use_two_step_credential_key([9; 32]);
    let started = start_configured_session_server(pool.clone(), Default::default(), |state| {
        state.client_ip_header = Some(CLIENT_HEADER.parse().unwrap());
    })
    .await;
    set_password(pool, BOOTSTRAP_OWNER_ID.parse().unwrap()).await;
    started
}

async fn set_password(pool: &PgPool, user: Uuid) {
    let hash = hash_password(&Password::new(PASSWORD)).unwrap();
    sqlx::query("INSERT INTO local_password_credentials (user_id, password_hash) VALUES ($1, $2) ON CONFLICT (user_id) DO UPDATE SET password_hash = EXCLUDED.password_hash")
        .bind(user)
        .bind(hash.as_phc())
        .execute(pool)
        .await
        .unwrap();
}

/// A workspace the bootstrap owner also owns.
async fn other_workspace(pool: &PgPool, identifier: &str) -> Uuid {
    let workspace = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO workspaces (id, slug, name, login_identifier) VALUES ($1, $2, $3, $4)",
    )
    .bind(workspace)
    .bind(identifier.replace('.', "-"))
    .bind(format!("Workspace {identifier}"))
    .bind(identifier)
    .execute(pool)
    .await
    .unwrap();
    AttricatRepository::system(pool.clone())
        .initialize_workspace(workspace)
        .await
        .unwrap();
    let membership = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO workspace_memberships (id, workspace_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(membership)
    .bind(workspace)
    .bind(BOOTSTRAP_OWNER_ID.parse::<Uuid>().unwrap())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_grants (id, workspace_id, membership_id, role_id, scope_type, scope_target_id) VALUES ($1, $2, $3, $4, 'workspace', $2)")
        .bind(Uuid::new_v4())
        .bind(workspace)
        .bind(membership)
        .bind(OWNER_ROLE_ID)
        .execute(pool)
        .await
        .unwrap();
    workspace
}

/// The cookies one browser holds, and the address it connects from.
#[derive(Clone, Default)]
struct Browser {
    cookies: BTreeMap<String, String>,
    address: String,
}

impl Browser {
    fn at(address: &str) -> Self {
        Self {
            address: address.to_owned(),
            ..Self::default()
        }
    }

    fn absorb(&mut self, response: &Response) {
        for value in response.headers().get_all(SET_COOKIE) {
            let pair = value.to_str().unwrap().split(';').next().unwrap();
            let (name, content) = pair.split_once('=').unwrap();
            if content.is_empty() {
                self.cookies.remove(name);
            } else {
                self.cookies.insert(name.to_owned(), content.to_owned());
            }
        }
    }

    fn request(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let cookie = self
            .cookies
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ");
        let mut builder = builder.header(CLIENT_HEADER, format!("10.0.0.1, {}", self.address));
        if !cookie.is_empty() {
            builder = builder.header("cookie", cookie);
        }
        if let Some(csrf) = self.cookies.get("attricat_csrf") {
            builder = builder.header("x-attricat-csrf", csrf);
        }
        builder
    }

    async fn get(&mut self, base: &str, path: &str) -> Response {
        let response = self
            .request(Client::new().get(format!("{base}{path}")))
            .send()
            .await
            .unwrap();
        self.absorb(&response);
        response
    }

    async fn post(&mut self, base: &str, path: &str, body: Value) -> Response {
        let response = self
            .request(Client::new().post(format!("{base}{path}")).json(&body))
            .send()
            .await
            .unwrap();
        self.absorb(&response);
        response
    }

    async fn put(&mut self, base: &str, path: &str, body: Value) -> Response {
        let response = self
            .request(Client::new().put(format!("{base}{path}")).json(&body))
            .send()
            .await
            .unwrap();
        self.absorb(&response);
        response
    }

    async fn sign_in(&mut self, base: &str, email: &str, password: &str) -> Response {
        self.post(
            base,
            "/auth/login",
            json!({ "email": email, "password": password }),
        )
        .await
    }

    fn signed_in(&self) -> bool {
        self.cookies.contains_key("attricat_session")
    }
}

/// Enrols the signed-in browser's account and returns its secret and
/// recovery codes.
async fn enrol(browser: &mut Browser, base: &str) -> (String, Vec<String>) {
    let (secret, codes, _) = enrol_with_code(browser, base).await;
    (secret, codes)
}

/// Like [`enrol`], also returning the code that confirmed the enrolment.
async fn enrol_with_code(browser: &mut Browser, base: &str) -> (String, Vec<String>, String) {
    let enrolment =
        expect_success(browser.post(base, "/auth/two-step/totp", json!({})).await).await;
    let secret = enrolment["secret"].as_str().unwrap().to_owned();
    assert!(
        enrolment["otpauth_uri"]
            .as_str()
            .unwrap()
            .starts_with("otpauth://totp/Attricat:")
    );
    let confirming = code(&secret, 0);
    let confirmed = expect_success(
        browser
            .post(
                base,
                "/auth/two-step/totp/confirm",
                json!({ "code": confirming }),
            )
            .await,
    )
    .await;
    let codes = confirmed["recovery_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|code| code.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(codes.len(), api::repository::RECOVERY_CODE_COUNT);
    (secret, codes, confirming)
}

/// The authenticator code `steps` time steps from now.
fn code(secret: &str, steps: i64) -> String {
    totp_code_for(secret, Utc::now() + Duration::seconds(30 * steps)).unwrap()
}

fn ticket(step: &Value) -> String {
    step["ticket"].as_str().unwrap().to_owned()
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_account_with_one_workspace_signs_in_without_naming_it(pool: PgPool) {
    let (base, server) = start(&pool).await;
    let mut browser = Browser::at("192.0.2.1");
    let session = expect_success(browser.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    assert_eq!(session["login_identifier"], "default.local");
    assert_eq!(session["two_step_pending"], false);
    assert!(browser.signed_in());
    assert!(browser.cookies.contains_key("attricat_device"));
    // Unknown addresses and wrong passwords are answered alike.
    let mut stranger = Browser::at("192.0.2.2");
    let unknown = expect_error(
        stranger
            .sign_in(&base, "nobody@example.test", PASSWORD)
            .await,
        StatusCode::UNAUTHORIZED,
        "invalid_credentials",
    )
    .await;
    let wrong = expect_error(
        stranger.sign_in(&base, OWNER_EMAIL, "wrong").await,
        StatusCode::UNAUTHORIZED,
        "invalid_credentials",
    )
    .await;
    assert_eq!(unknown, wrong);
    // So is a workspace identifier nobody uses.
    expect_error(
        stranger
            .post(
                &base,
                "/auth/login",
                json!({ "login_identifier": "missing.example", "email": OWNER_EMAIL, "password": PASSWORD }),
            )
            .await,
        StatusCode::UNAUTHORIZED,
        "invalid_credentials",
    )
    .await;
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn several_workspaces_are_listed_only_after_the_password(pool: PgPool) {
    let (base, server) = start(&pool).await;
    let second = other_workspace(&pool, "second.example").await;
    let mut browser = Browser::at("192.0.2.1");
    let step = expect_success(browser.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    assert_eq!(step["sign_in_step"], "choose_workspace");
    assert!(!browser.signed_in());
    let identifiers = step["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|workspace| workspace["login_identifier"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(identifiers, ["default.local", "second.example"]);
    // A workspace the account does not belong to is answered like one that
    // does not exist.
    let stranger = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces (id, slug, name, login_identifier) VALUES ($1, 'foreign', 'Foreign', 'foreign.example')")
        .bind(stranger)
        .execute(&pool)
        .await
        .unwrap();
    let foreign = expect_error(
        browser
            .post(
                &base,
                "/auth/login/workspace",
                json!({ "ticket": ticket(&step), "workspace_id": stranger }),
            )
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    let missing = expect_error(
        browser
            .post(
                &base,
                "/auth/login/workspace",
                json!({ "ticket": ticket(&step), "workspace_id": Uuid::new_v4() }),
            )
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    assert_eq!(foreign, missing);
    let session = expect_success(
        browser
            .post(
                &base,
                "/auth/login/workspace",
                json!({ "ticket": ticket(&step), "workspace_id": second }),
            )
            .await,
    )
    .await;
    assert_eq!(session["login_identifier"], "second.example");
    assert!(browser.signed_in());
    // A ticket signs in once.
    expect_error(
        Browser::at("192.0.2.1")
            .post(
                &base,
                "/auth/login/workspace",
                json!({ "ticket": ticket(&step), "workspace_id": second }),
            )
            .await,
        StatusCode::GONE,
        "sign_in_expired",
    )
    .await;
    // Nor does a made-up one get anywhere.
    expect_error(
        Browser::at("192.0.2.1")
            .post(
                &base,
                "/auth/login/workspace",
                json!({ "ticket": "not-a-ticket", "workspace_id": second }),
            )
            .await,
        StatusCode::GONE,
        "sign_in_expired",
    )
    .await;
    // Naming a workspace still signs in directly.
    let named = expect_success(
        Browser::at("192.0.2.1")
            .post(
                &base,
                "/auth/login",
                json!({ "login_identifier": "second.example", "email": OWNER_EMAIL, "password": PASSWORD }),
            )
            .await,
    )
    .await;
    assert_eq!(named["login_identifier"], "second.example");
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_account_without_workspaces_cannot_sign_in(pool: PgPool) {
    let (base, server) = start(&pool).await;
    let loner = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, email) VALUES ($1, 'loner@example.test')")
        .bind(loner)
        .execute(&pool)
        .await
        .unwrap();
    set_password(&pool, loner).await;
    expect_error(
        Browser::at("192.0.2.1")
            .sign_in(&base, "loner@example.test", PASSWORD)
            .await,
        StatusCode::FORBIDDEN,
        "no_active_workspace",
    )
    .await;
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn two_step_login_asks_for_a_code_after_the_password(pool: PgPool) {
    let (base, server) = start(&pool).await;
    let mut first = Browser::at("192.0.2.1");
    expect_success(first.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    let (secret, recovery_codes, confirming) = enrol_with_code(&mut first, &base).await;
    let status = expect_success(first.get(&base, "/auth/two-step").await).await;
    assert_eq!(status["enabled"], true);
    assert_eq!(
        status["recovery_codes_remaining"],
        api::repository::RECOVERY_CODE_COUNT
    );
    // Enrolling again is refused.
    expect_error(
        first.post(&base, "/auth/two-step/totp", json!({})).await,
        StatusCode::CONFLICT,
        "two_step_already_enabled",
    )
    .await;

    let mut second = Browser::at("192.0.2.2");
    let step = expect_success(second.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    assert_eq!(step["sign_in_step"], "two_step");
    assert!(step.get("workspaces").is_none());
    assert!(!second.signed_in());
    // The ticket alone chooses nothing.
    expect_error(
        second
            .post(
                &base,
                "/auth/login/workspace",
                json!({ "ticket": ticket(&step), "workspace_id": BOOTSTRAP_WORKSPACE_ID }),
            )
            .await,
        StatusCode::GONE,
        "sign_in_expired",
    )
    .await;
    expect_error(
        second
            .post(
                &base,
                "/auth/login/two-step",
                json!({ "ticket": ticket(&step), "code": "000000" }),
            )
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "two_step_code_invalid",
    )
    .await;
    // The code the enrolment used cannot be used again.
    expect_error(
        second
            .post(
                &base,
                "/auth/login/two-step",
                json!({ "ticket": ticket(&step), "code": confirming }),
            )
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "two_step_code_invalid",
    )
    .await;
    let session = expect_success(
        second
            .post(
                &base,
                "/auth/login/two-step",
                json!({ "ticket": ticket(&step), "code": code(&secret, 1) }),
            )
            .await,
    )
    .await;
    assert_eq!(session["login_identifier"], "default.local");
    assert!(second.signed_in());

    // A recovery code works once, written any way.
    let mut third = Browser::at("192.0.2.3");
    let step = expect_success(third.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    let recovery = recovery_codes[0].to_uppercase().replace('-', " ");
    expect_success(
        third
            .post(
                &base,
                "/auth/login/two-step",
                json!({ "ticket": ticket(&step), "code": recovery }),
            )
            .await,
    )
    .await;
    let mut fourth = Browser::at("192.0.2.4");
    let step = expect_success(fourth.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    expect_error(
        fourth
            .post(
                &base,
                "/auth/login/two-step",
                json!({ "ticket": ticket(&step), "code": recovery_codes[0] }),
            )
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "two_step_code_invalid",
    )
    .await;
    let events: Vec<Value> = sqlx::query_scalar(
        "SELECT metadata FROM audit_events WHERE action = 'auth.sign_in' ORDER BY occurred_at",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(
        events
            .iter()
            .any(|metadata| metadata["two_step_method"] == "recovery_code")
    );
    assert!(
        events
            .iter()
            .any(|metadata| metadata["two_step_method"] == "totp")
    );
    let enabled: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'auth.two_step.enable'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(enabled, 1);
    // The secret is sealed at rest.
    let stored: Vec<u8> = sqlx::query_scalar("SELECT secret_ciphertext FROM user_totp_credentials")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(
        !stored
            .windows(secret.len())
            .any(|window| window == secret.as_bytes())
    );
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn wrong_codes_end_the_sign_in(pool: PgPool) {
    let (base, server) = start(&pool).await;
    let mut first = Browser::at("192.0.2.1");
    expect_success(first.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    let (secret, _) = enrol(&mut first, &base).await;
    let mut attacker = Browser::at("198.51.100.9");
    let step = expect_success(attacker.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    for _ in 0..TWO_STEP_FAILURES_PER_SIGN_IN - 1 {
        expect_error(
            attacker
                .post(
                    &base,
                    "/auth/login/two-step",
                    json!({ "ticket": ticket(&step), "code": "000000" }),
                )
                .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "two_step_code_invalid",
        )
        .await;
    }
    expect_error(
        attacker
            .post(
                &base,
                "/auth/login/two-step",
                json!({ "ticket": ticket(&step), "code": "000000" }),
            )
            .await,
        StatusCode::GONE,
        "sign_in_expired",
    )
    .await;
    // Even the right code no longer helps that sign-in.
    expect_error(
        attacker
            .post(
                &base,
                "/auth/login/two-step",
                json!({ "ticket": ticket(&step), "code": code(&secret, 1) }),
            )
            .await,
        StatusCode::GONE,
        "sign_in_expired",
    )
    .await;
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn two_step_changes_need_a_code_and_the_password(pool: PgPool) {
    let (base, server) = start(&pool).await;
    let mut browser = Browser::at("192.0.2.1");
    expect_success(browser.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    expect_error(
        browser
            .post(
                &base,
                "/auth/two-step/totp/confirm",
                json!({ "code": "123456" }),
            )
            .await,
        StatusCode::CONFLICT,
        "two_step_not_enabled",
    )
    .await;
    let (secret, old_codes) = enrol(&mut browser, &base).await;
    let regenerated = expect_success(
        browser
            .post(
                &base,
                "/auth/two-step/recovery-codes",
                json!({ "code": code(&secret, 1) }),
            )
            .await,
    )
    .await;
    assert_ne!(regenerated["recovery_codes"][0], old_codes[0]);
    expect_error(
        browser
            .post(
                &base,
                "/auth/two-step/disable",
                json!({ "code": old_codes[1], "password": PASSWORD }),
            )
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "two_step_code_invalid",
    )
    .await;
    expect_error(
        browser
            .post(
                &base,
                "/auth/two-step/disable",
                json!({ "code": regenerated["recovery_codes"][0], "password": "wrong" }),
            )
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "current_password_incorrect",
    )
    .await;
    assert_eq!(
        browser
            .post(
                &base,
                "/auth/two-step/disable",
                json!({ "code": regenerated["recovery_codes"][0], "password": PASSWORD }),
            )
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    let status = expect_success(browser.get(&base, "/auth/two-step").await).await;
    assert_eq!(status["enabled"], false);
    assert_eq!(status["recovery_codes_remaining"], 0);
    // Signing in no longer asks for a code.
    expect_success(
        Browser::at("192.0.2.2")
            .sign_in(&base, OWNER_EMAIL, PASSWORD)
            .await,
    )
    .await;
    server.abort();
}

/// Adds a member with a password to the bootstrap workspace.
async fn member(pool: &PgPool, email: &str) -> Uuid {
    let (user, _) = add_workspace_user(pool).await;
    sqlx::query("UPDATE users SET email = $2 WHERE id = $1")
        .bind(user)
        .bind(email)
        .execute(pool)
        .await
        .unwrap();
    set_password(pool, user).await;
    user
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_workspace_can_require_two_step_login(pool: PgPool) {
    let (base, server) = start(&pool).await;
    let mut owner = Browser::at("192.0.2.1");
    expect_success(owner.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    // An owner without two-step login cannot require it of everyone.
    expect_error(
        owner
            .put(
                &base,
                "/workspace/two-step-requirement",
                json!({ "required": true }),
            )
            .await,
        StatusCode::CONFLICT,
        "two_step_not_enabled",
    )
    .await;
    enrol(&mut owner, &base).await;
    member(&pool, "member@example.test").await;
    let requirement = expect_success(
        owner
            .put(
                &base,
                "/workspace/two-step-requirement",
                json!({ "required": true }),
            )
            .await,
    )
    .await;
    assert_eq!(requirement["required"], true);
    assert_eq!(requirement["members_without_two_step"], 1);
    // The owner's own session stays usable.
    expect_success(owner.get(&base, "/blueprints").await).await;

    let mut member_browser = Browser::at("192.0.2.2");
    let session = expect_success(
        member_browser
            .sign_in(&base, "member@example.test", PASSWORD)
            .await,
    )
    .await;
    assert_eq!(session["two_step_pending"], true);
    expect_error(
        member_browser
            .put(
                &base,
                "/auth/display-name",
                json!({ "display_name": "Member Name" }),
            )
            .await,
        StatusCode::FORBIDDEN,
        "two_step_enrollment_required",
    )
    .await;
    expect_error(
        member_browser
            .post(
                &base,
                "/personal-access-tokens",
                json!({ "label": "escape", "permissions": [] }),
            )
            .await,
        StatusCode::FORBIDDEN,
        "two_step_enrollment_required",
    )
    .await;
    assert_eq!(
        expect_success(member_browser.get(&base, "/auth/session").await).await["two_step_pending"],
        true
    );
    let (secret, _) = enrol(&mut member_browser, &base).await;
    assert_eq!(
        expect_success(member_browser.get(&base, "/auth/session").await).await["two_step_pending"],
        false
    );
    expect_success(
        member_browser
            .put(
                &base,
                "/auth/display-name",
                json!({ "display_name": "Member Name" }),
            )
            .await,
    )
    .await;
    // Two-step login cannot be turned off while a workspace requires it.
    expect_error(
        member_browser
            .post(
                &base,
                "/auth/two-step/disable",
                json!({ "code": code(&secret, 1), "password": PASSWORD }),
            )
            .await,
        StatusCode::CONFLICT,
        "two_step_required",
    )
    .await;
    // Only owners set the requirement.
    expect_error(
        member_browser
            .put(
                &base,
                "/workspace/two-step-requirement",
                json!({ "required": false }),
            )
            .await,
        StatusCode::FORBIDDEN,
        "forbidden",
    )
    .await;
    let actions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'workspace.two_step_requirement.update'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(actions, 1);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_session_from_before_the_requirement_proves_a_code(pool: PgPool) {
    let (base, server) = start(&pool).await;
    let mut owner = Browser::at("192.0.2.1");
    expect_success(owner.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    enrol(&mut owner, &base).await;
    member(&pool, "member@example.test").await;
    let mut member_browser = Browser::at("192.0.2.2");
    expect_success(
        member_browser
            .sign_in(&base, "member@example.test", PASSWORD)
            .await,
    )
    .await;
    let (secret, _) = enrol(&mut member_browser, &base).await;
    // A session that signed in before enrolling, in another browser.
    let mut older = Browser::at("192.0.2.3");
    let step = expect_success(older.sign_in(&base, "member@example.test", PASSWORD).await).await;
    expect_success(
        older
            .post(
                &base,
                "/auth/login/two-step",
                json!({ "ticket": ticket(&step), "code": code(&secret, 1) }),
            )
            .await,
    )
    .await;
    sqlx::query("UPDATE browser_sessions SET two_step_verified_at = NULL")
        .execute(&pool)
        .await
        .unwrap();
    expect_success(
        owner
            .put(
                &base,
                "/workspace/two-step-requirement",
                json!({ "required": true }),
            )
            .await,
    )
    .await;
    expect_error(
        older
            .put(
                &base,
                "/auth/display-name",
                json!({ "display_name": "Member Name" }),
            )
            .await,
        StatusCode::FORBIDDEN,
        "two_step_enrollment_required",
    )
    .await;
    expect_error(
        older
            .post(&base, "/auth/two-step/verify", json!({ "code": "000000" }))
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "two_step_code_invalid",
    )
    .await;
    // Time passes, so the app shows a code not used yet.
    sqlx::query("UPDATE user_totp_credentials SET last_used_step = last_used_step - 3")
        .execute(&pool)
        .await
        .unwrap();
    let session = expect_success(
        older
            .post(
                &base,
                "/auth/two-step/verify",
                json!({ "code": code(&secret, 0) }),
            )
            .await,
    )
    .await;
    assert_eq!(session["two_step_pending"], false);
    expect_success(
        older
            .put(
                &base,
                "/auth/display-name",
                json!({ "display_name": "Member Name" }),
            )
            .await,
    )
    .await;
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_browser_that_signed_in_before_is_not_locked_out(pool: PgPool) {
    let (base, server) = start(&pool).await;
    let mut known = Browser::at("192.0.2.1");
    expect_success(known.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    assert_eq!(
        known.post(&base, "/auth/logout", json!({})).await.status(),
        StatusCode::NO_CONTENT
    );
    assert!(known.cookies.contains_key("attricat_device"));
    // Someone guesses from many addresses until the account's shared budget
    // is spent.
    for attempt in 0..LOGIN_ATTEMPTS_PER_WINDOW {
        expect_error(
            Browser::at(&format!("203.0.113.{attempt}"))
                .sign_in(&base, OWNER_EMAIL, "guess")
                .await,
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
        )
        .await;
    }
    let mut new_browser = Browser::at("192.0.2.77");
    expect_error(
        new_browser.sign_in(&base, OWNER_EMAIL, PASSWORD).await,
        StatusCode::TOO_MANY_REQUESTS,
        "rate_limited",
    )
    .await;
    // The browser that signed in before still can, on any address.
    known.address = "192.0.2.200".to_owned();
    expect_success(known.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    // A stolen-looking device cookie for another account does not help.
    let mut forged = Browser::at("198.51.100.1");
    forged.cookies.insert(
        "attricat_device".to_owned(),
        known.cookies["attricat_device"].clone(),
    );
    member(&pool, "member@example.test").await;
    for _ in 0..LOGIN_ATTEMPTS_PER_WINDOW {
        forged.sign_in(&base, "member@example.test", "guess").await;
    }
    expect_error(
        Browser::at("192.0.2.78")
            .sign_in(&base, "member@example.test", PASSWORD)
            .await,
        StatusCode::TOO_MANY_REQUESTS,
        "rate_limited",
    )
    .await;
    // A known browser guessing spends only its own budget.
    for _ in 0..LOGIN_ATTEMPTS_PER_WINDOW {
        known.sign_in(&base, OWNER_EMAIL, "guess").await;
    }
    expect_error(
        known.sign_in(&base, OWNER_EMAIL, PASSWORD).await,
        StatusCode::TOO_MANY_REQUESTS,
        "rate_limited",
    )
    .await;
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn one_address_cannot_guess_across_many_accounts(pool: PgPool) {
    let (base, server) = start(&pool).await;
    let mut attacker = Browser::at("198.51.100.7");
    for attempt in 0..CLIENT_LOGIN_FAILURES_PER_WINDOW {
        expect_error(
            attacker
                .sign_in(&base, &format!("person-{attempt}@example.test"), "guess")
                .await,
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
        )
        .await;
    }
    expect_error(
        attacker.sign_in(&base, OWNER_EMAIL, PASSWORD).await,
        StatusCode::TOO_MANY_REQUESTS,
        "rate_limited",
    )
    .await;
    // Other addresses, and the account itself, are unaffected.
    expect_success(
        Browser::at("192.0.2.1")
            .sign_in(&base, OWNER_EMAIL, PASSWORD)
            .await,
    )
    .await;
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn failed_sign_ins_do_not_block_a_password_change(pool: PgPool) {
    let (base, server) = start(&pool).await;
    let mut browser = Browser::at("192.0.2.1");
    expect_success(browser.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    for attempt in 0..LOGIN_ATTEMPTS_PER_WINDOW {
        Browser::at(&format!("203.0.113.{attempt}"))
            .sign_in(&base, OWNER_EMAIL, "guess")
            .await;
    }
    expect_success(
        browser
            .post(
                &base,
                "/auth/password",
                json!({ "current_password": PASSWORD, "new_password": "Another-correct-horse-8-battery" }),
            )
            .await,
    )
    .await;
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn a_password_session_switches_between_its_workspaces(pool: PgPool) {
    let (base, server) = start(&pool).await;
    let second = other_workspace(&pool, "second.example").await;
    let mut browser = Browser::at("192.0.2.1");
    expect_success(
        browser
            .post(
                &base,
                "/auth/login",
                json!({ "login_identifier": "default.local", "email": OWNER_EMAIL, "password": PASSWORD }),
            )
            .await,
    )
    .await;
    let listed = expect_success(browser.get(&base, "/auth/workspaces").await).await;
    let entries = listed["workspaces"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["current"], true);
    assert_eq!(entries[0]["switchable"], false);
    assert_eq!(entries[1]["switchable"], true);
    let before = browser.clone();
    let authenticated_at: chrono::DateTime<Utc> =
        sqlx::query_scalar("SELECT authenticated_at FROM browser_sessions")
            .fetch_one(&pool)
            .await
            .unwrap();
    // A workspace the account is not in is answered like none.
    let foreign = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces (id, slug, name, login_identifier) VALUES ($1, 'foreign', 'Foreign', 'foreign.example')")
        .bind(foreign)
        .execute(&pool)
        .await
        .unwrap();
    let refused = expect_error(
        browser
            .post(
                &base,
                "/auth/workspaces/switch",
                json!({ "workspace_id": foreign }),
            )
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    let missing = expect_error(
        browser
            .post(
                &base,
                "/auth/workspaces/switch",
                json!({ "workspace_id": Uuid::new_v4() }),
            )
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    assert_eq!(refused, missing);
    let switched = expect_success(
        browser
            .post(
                &base,
                "/auth/workspaces/switch",
                json!({ "workspace_id": second }),
            )
            .await,
    )
    .await;
    assert_eq!(switched["login_identifier"], "second.example");
    assert_eq!(
        expect_success(browser.get(&base, "/auth/session").await).await["login_identifier"],
        "second.example"
    );
    // The old session ends, and the new one keeps the sign-in's age.
    let mut before = before;
    expect_error(
        before.get(&base, "/auth/session").await,
        StatusCode::UNAUTHORIZED,
        "unauthenticated",
    )
    .await;
    let carried: chrono::DateTime<Utc> = sqlx::query_scalar(
        "SELECT authenticated_at FROM browser_sessions WHERE workspace_id = $1 AND revoked_at IS NULL",
    )
    .bind(second)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(carried, authenticated_at);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE workspace_id = $1 AND action = 'auth.sign_in'",
    )
    .bind(second)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn switching_into_a_two_step_workspace_keeps_its_requirement(pool: PgPool) {
    let (base, server) = start(&pool).await;
    let second = other_workspace(&pool, "second.example").await;
    sqlx::query("UPDATE workspaces SET two_step_required = true WHERE id = $1")
        .bind(second)
        .execute(&pool)
        .await
        .unwrap();
    let mut browser = Browser::at("192.0.2.1");
    expect_success(
        browser
            .post(
                &base,
                "/auth/login",
                json!({ "login_identifier": "default.local", "email": OWNER_EMAIL, "password": PASSWORD }),
            )
            .await,
    )
    .await;
    let switched = expect_success(
        browser
            .post(
                &base,
                "/auth/workspaces/switch",
                json!({ "workspace_id": second }),
            )
            .await,
    )
    .await;
    assert_eq!(switched["two_step_pending"], true);
    expect_error(
        browser.get(&base, "/blueprints").await,
        StatusCode::FORBIDDEN,
        "two_step_enrollment_required",
    )
    .await;
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn operators_route_email_domains_to_workspaces(pool: PgPool) {
    use_two_step_credential_key([9; 32]);
    let operator_secret = "operator-test-token-with-enough-bytes";
    let (base, server) =
        start_configured_session_server(pool.clone(), Default::default(), |state| {
            state.operator_token = Some(api::http::OperatorToken::new(operator_secret));
        })
        .await;
    let second = other_workspace(&pool, "second.example").await;
    let operator = |builder: reqwest::RequestBuilder| {
        builder.header("authorization", format!("Bearer {operator_secret}"))
    };
    let client = Client::new();
    let path = format!("{base}/operator/workspaces/{BOOTSTRAP_WORKSPACE_ID}/sign-in-domains");
    let saved = expect_success(
        operator(client.put(&path))
            .json(&json!({ "domains": [" Example.COM ", "example.com", "corp.example.org"] }))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(saved["domains"], json!(["corp.example.org", "example.com"]));
    assert_eq!(
        expect_success(operator(client.get(&path)).send().await.unwrap()).await,
        saved
    );
    expect_error(
        operator(client.put(format!(
            "{base}/operator/workspaces/{second}/sign-in-domains"
        )))
        .json(&json!({ "domains": ["example.com"] }))
        .send()
        .await
        .unwrap(),
        StatusCode::CONFLICT,
        "sign_in_domain_taken",
    )
    .await;
    expect_error(
        operator(client.put(&path))
            .json(&json!({ "domains": ["not a domain"] }))
            .send()
            .await
            .unwrap(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_sign_in_domain",
    )
    .await;
    // Members cannot route domains.
    assert_eq!(
        client.get(&path).send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'workspace.sign_in_domains.update'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    server.abort();
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn an_operator_removes_a_lost_second_step(pool: PgPool) {
    use_two_step_credential_key([9; 32]);
    let operator_secret = "operator-test-token-with-enough-bytes";
    let (base, server) =
        start_configured_session_server(pool.clone(), Default::default(), |state| {
            state.operator_token = Some(api::http::OperatorToken::new(operator_secret));
        })
        .await;
    set_password(&pool, BOOTSTRAP_OWNER_ID.parse().unwrap()).await;
    let mut browser = Browser::at("192.0.2.1");
    expect_success(browser.sign_in(&base, OWNER_EMAIL, PASSWORD).await).await;
    enrol(&mut browser, &base).await;
    let reset = |workspace: &str, user: &str| {
        Client::new()
            .delete(format!(
                "{base}/operator/workspaces/{workspace}/members/{user}/two-step"
            ))
            .bearer_auth(operator_secret)
            .send()
    };
    // Only for a member of the named workspace.
    let other = Uuid::new_v4();
    sqlx::query("INSERT INTO workspaces (id, slug, name, login_identifier) VALUES ($1, 'unrelated', 'Unrelated', 'unrelated.example')")
        .bind(other)
        .execute(&pool)
        .await
        .unwrap();
    expect_error(
        reset(&other.to_string(), BOOTSTRAP_OWNER_ID).await.unwrap(),
        StatusCode::NOT_FOUND,
        "not_found",
    )
    .await;
    assert_eq!(
        reset(BOOTSTRAP_WORKSPACE_ID, BOOTSTRAP_OWNER_ID)
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    expect_error(
        reset(BOOTSTRAP_WORKSPACE_ID, BOOTSTRAP_OWNER_ID)
            .await
            .unwrap(),
        StatusCode::CONFLICT,
        "two_step_not_enabled",
    )
    .await;
    // Signing in asks for the password only again.
    let session = expect_success(
        Browser::at("192.0.2.2")
            .sign_in(&base, OWNER_EMAIL, PASSWORD)
            .await,
    )
    .await;
    assert_eq!(session["login_identifier"], "default.local");
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'auth.two_step.reset'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    server.abort();
}
