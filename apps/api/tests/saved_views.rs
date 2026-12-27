use crate::support;
use support::*;

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn saved_views_are_scoped_and_link_snapshots_are_reusable(pool: PgPool) {
    let (base_url, _server) = start_server(pool).await;
    let client = authenticated_client();
    let state = json!({"blueprint":"asset","query":"laptop","attributeFilters":[{"field":"name","operator":"contains","value":"think"}]});
    let payload =
        json!({"kind":"explorer_search","name":"Laptops","visibility":"private","state":state});
    let created = client
        .post(format!("{base_url}/saved-views"))
        .json(&payload)
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), 201);
    let view: Value = created.json().await.unwrap();
    let id = view["id"].as_str().unwrap();
    let listed: Value = client
        .get(format!("{base_url}/saved-views"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    assert_eq!(listed["items"][0]["state"], state);
    for (search, expected) in [("LAPT", 1), ("desktops", 0)] {
        let filtered: Value = client
            .get(format!("{base_url}/saved-views"))
            .query(&[("q", search)])
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            filtered["items"].as_array().unwrap().len(),
            expected,
            "{search}"
        );
    }
    let too_long = "x".repeat(121);
    assert_eq!(
        client
            .get(format!("{base_url}/saved-views"))
            .query(&[("q", too_long.as_str())])
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    let loaded: Value = client
        .get(format!("{base_url}/saved-views/{id}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(loaded["name"], "Laptops");
    let changed: Value = client.put(format!("{base_url}/saved-views/{id}")).json(&json!({"kind":"explorer_search","name":"Hardware","visibility":"workspace","state":state})).send().await.unwrap().json().await.unwrap();
    assert_eq!(changed["name"], "Hardware");
    // The limit counts characters, so letters of several bytes take one each.
    for (length, status) in [(120, 200), (121, 422)] {
        let renamed = client
            .put(format!("{base_url}/saved-views/{id}"))
            .json(&json!({"kind":"explorer_search","name":"ż".repeat(length),"visibility":"workspace","state":state}))
            .send()
            .await
            .unwrap();
        assert_eq!(renamed.status(), status, "{length} characters");
    }
    let link_payload = json!({"kind":"explorer_search","state":state});
    let first: Value = client
        .post(format!("{base_url}/view-state-links"))
        .json(&link_payload)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let second: Value = client
        .post(format!("{base_url}/view-state-links"))
        .json(&link_payload)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(first["id"], second["id"]);
    let with_defaults = json!({"kind":"explorer_search","state":{"blueprint":"asset","query":"laptop","context":"default","allVersions":false,"attributeFilters":[{"field":"name","operator":"contains","value":"think"}],"relationshipFacets":[]}});
    let normalized: Value = client
        .post(format!("{base_url}/view-state-links"))
        .json(&with_defaults)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(first["id"], normalized["id"]);
    let link_id = first["id"].as_str().unwrap();
    let linked: Value = client
        .get(format!("{base_url}/view-state-links/{link_id}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(linked["state"], state);
    assert_eq!(
        reqwest::Client::new()
            .get(format!("{base_url}/view-state-links/{link_id}"))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        client
            .get(format!(
                "{base_url}/saved-views/{}",
                first["id"].as_str().unwrap()
            ))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    assert_eq!(
        client
            .get(format!("{base_url}/view-state-links/{id}"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    assert_eq!(
        client
            .delete(format!("{base_url}/saved-views/{id}"))
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(
        client
            .get(format!("{base_url}/saved-views/{id}"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    assert_eq!(client.post(format!("{base_url}/saved-views")).json(&json!({"kind":"explorer_search","name":"Bad","visibility":"private","state":{"blueprint":"asset","attributeFilters":[{"field":"","operator":"eq","value":1}]}})).send().await.unwrap().status(), 422);
    assert_eq!(
        client
            .post(format!("{base_url}/saved-views"))
            .json(&json!({"kind":"dashboard","name":"Bad","visibility":"private","state":state}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn saved_views_and_links_keep_the_browse_rail(pool: PgPool) {
    let (base_url, _server) = start_server(pool).await;
    let client = authenticated_client();
    let state = json!({
        "blueprint": "vehicle",
        "browseBy": "model.body_type",
        "relationshipFacets": [{
            "field": "model.body_type",
            "selectedIds": ["00000000-0000-4000-8000-0000000000aa"],
            "targetBlueprint": "body_type",
            "hierarchyField": "parent",
        }],
    });
    let view: Value = client
        .post(format!("{base_url}/saved-views"))
        .json(
            &json!({"kind":"explorer_search","name":"Sedans","visibility":"private","state":state}),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(view["state"], state);
    let link: Value = client
        .post(format!("{base_url}/view-state-links"))
        .json(&json!({"kind":"explorer_search","state":{"blueprint":"vehicle","browseBy":false}}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(link["state"]["browseBy"], false);
    let invalid = client
        .post(format!("{base_url}/view-state-links"))
        .json(
            &json!({"kind":"explorer_search","state":{"blueprint":"vehicle","browseBy":"a.b.c.d"}}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(invalid.status(), 422);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn saved_search_names_are_unique_among_visible_searches(pool: PgPool) {
    let (base_url, _server) = start_server(pool).await;
    let client = authenticated_client();
    let state = json!({"blueprint":"asset","query":"laptop"});
    let create = |name: &str| {
        client
            .post(format!("{base_url}/saved-views"))
            .json(
                &json!({"kind":"explorer_search","name":name,"visibility":"private","state":state}),
            )
            .send()
    };
    assert_eq!(create("Laptops").await.unwrap().status(), 201);
    let duplicate = create(" laptops ").await.unwrap();
    assert_eq!(duplicate.status(), 409);
    let duplicate: Value = duplicate.json().await.unwrap();
    assert_eq!(duplicate["error"]["code"], "saved_search_name_taken");

    let other: Value = create("Desktops").await.unwrap().json().await.unwrap();
    let rename = |name: &str| {
        client
            .put(format!(
                "{base_url}/saved-views/{}",
                other["id"].as_str().unwrap()
            ))
            .json(
                &json!({"kind":"explorer_search","name":name,"visibility":"private","state":state}),
            )
            .send()
    };
    assert_eq!(rename("LAPTOPS").await.unwrap().status(), 409);
    // Saving a search under its own name is not a conflict.
    assert_eq!(rename("Desktops").await.unwrap().status(), 200);
}

#[sqlx::test(migrator = "api::MIGRATOR")]
async fn concurrent_saves_of_one_name_keep_it_unique(pool: PgPool) {
    let (base_url, _server) = start_server(pool).await;
    let client = authenticated_client();
    let state = json!({"blueprint":"asset","query":"laptop"});
    let creates = (0..8).map(|_| {
        client
            .post(format!("{base_url}/saved-views"))
            .json(
                &json!({"kind":"explorer_search","name":"Laptops","visibility":"workspace","state":state}),
            )
            .send()
    });
    let statuses: Vec<u16> = futures_util::future::join_all(creates)
        .await
        .into_iter()
        .map(|response| response.unwrap().status().as_u16())
        .collect();
    assert_eq!(
        statuses.iter().filter(|status| **status == 201).count(),
        1,
        "{statuses:?}"
    );
}
