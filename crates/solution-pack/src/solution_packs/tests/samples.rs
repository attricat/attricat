//! Sample records: unique keys, status values, bundled files and context mappings.

use super::*;

pub(super) const PNG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nnot-a-real-image";

pub(super) const PDF_BYTES: &[u8] = b"%PDF-1.7\nsynthetic";

pub(super) fn sample_seed_archive(
    sample: &[u8],
    file_paths: &[(&'static str, &'static [u8])],
) -> Vec<u8> {
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"]
        .as_array_mut()
        .unwrap()
        .push(resource(
            "blueprints/document",
            "blueprints/document.yaml",
            DOCUMENT_BLUEPRINT,
        ));
    manifest["resources"]["contexts"] =
        json!([resource("contexts/eu", "contexts/eu.json", EU_CONTEXT)]);
    manifest["resources"]["sample_data"] = json!({
        "key": "sample-data/default",
        "path": "sample-data/sample-data.json",
        "sha256": digest(sample),
        "files": file_paths.iter().map(|(path, bytes)| json!({"path": path, "sha256": digest(bytes)})).collect::<Vec<_>>(),
    });
    let mut files = valid_files();
    files.push(("blueprints/document.yaml", DOCUMENT_BLUEPRINT));
    files.push(("contexts/eu.json", EU_CONTEXT));
    files.push(("sample-data/sample-data.json", sample));
    files.extend_from_slice(file_paths);
    archive(&manifest, &files)
}

pub(super) fn document_sample(record: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "format_version": 1,
        "kind": "solution_pack_sample_data",
        "classification": "synthetic",
        "records": [record],
    }))
    .unwrap()
}

#[test]
fn samples_cannot_share_a_unique_key() {
    let keyed = format!(
        "{}unique_keys:\n  - code: title\n    attributes: [title]\n",
        String::from_utf8(DOCUMENT_BLUEPRINT.to_vec()).unwrap()
    );
    let keyed: &'static [u8] = Box::leak(keyed.into_bytes().into_boxed_slice());
    let archive_for = |titles: [&str; 2]| {
        let sample = serde_json::to_vec(&json!({
            "format_version": 1,
            "kind": "solution_pack_sample_data",
            "classification": "synthetic",
            "records": titles.iter().enumerate().map(|(index, title)| json!({
                "key": format!("sample-records/doc-{index}"),
                "blueprint": "blueprints/document",
                "facts": [{"attribute": "blueprints/document/attributes/title", "value": title}],
                "relationships": []
            })).collect::<Vec<_>>(),
        }))
        .unwrap();
        let sample: &'static [u8] = Box::leak(sample.into_boxed_slice());
        let mut manifest = manifest_value();
        manifest["resources"]["blueprints"]
            .as_array_mut()
            .unwrap()
            .push(resource(
                "blueprints/document",
                "blueprints/document.yaml",
                keyed,
            ));
        manifest["resources"]["sample_data"] = json!({
            "key": "sample-data/default",
            "path": "sample-data/sample-data.json",
            "sha256": digest(sample),
            "files": [],
        });
        let mut files = valid_files();
        files.push(("blueprints/document.yaml", keyed));
        files.push(("sample-data/sample-data.json", sample));
        archive(&manifest, &files)
    };
    assert!(ValidatedSolutionPack::from_tar_zst(&archive_for(["Spec one", "Spec two"])).is_ok());
    // Compared like stored keys: trimmed, whitespace collapsed, case folded.
    assert_invalid(
        &archive_for(["Sample  spec", " sample SPEC"]),
        "share unique key 'title'",
    );
}

#[test]
fn samples_cannot_set_status_values() {
    let statused = format!(
        "{}  - code: state\n    value_type: string\n    value_schema: '{{\"type\":\"string\",\"enum\":[\"draft\"],\"x-attricat-status\":{{\"version\":1,\"options\":[{{\"code\":\"draft\",\"label\":\"Draft\"}}]}}}}'\n",
        String::from_utf8(DOCUMENT_BLUEPRINT.to_vec()).unwrap()
    );
    let statused: &'static [u8] = Box::leak(statused.into_bytes().into_boxed_slice());
    let sample = document_sample(json!({
        "key": "sample-records/doc",
        "blueprint": "blueprints/document",
        "facts": [
            {"attribute": "blueprints/document/attributes/title", "value": "Spec"},
            {"attribute": "blueprints/document/attributes/state", "value": "draft"}
        ],
        "relationships": []
    }));
    let sample: &'static [u8] = Box::leak(sample.into_boxed_slice());
    let mut manifest = manifest_value();
    manifest["resources"]["blueprints"]
        .as_array_mut()
        .unwrap()
        .push(resource(
            "blueprints/document",
            "blueprints/document.yaml",
            statused,
        ));
    manifest["resources"]["sample_data"] = json!({
        "key": "sample-data/default",
        "path": "sample-data/sample-data.json",
        "sha256": digest(sample),
        "files": [],
    });
    let mut files = valid_files();
    files.push(("blueprints/document.yaml", statused));
    files.push(("sample-data/sample-data.json", sample));
    assert_invalid(
        &archive(&manifest, &files),
        "cannot set status or principal attribute",
    );
}

#[test]
fn samples_attach_bundled_files_and_set_contextual_values() {
    let valid = json!({
        "key": "sample-records/spec",
        "blueprint": "blueprints/document",
        "facts": [
            {"attribute": "blueprints/document/attributes/title", "value": "Sample specification"},
            {"attribute": "blueprints/document/attributes/summary", "value": "Default summary"},
            {"attribute": "blueprints/document/attributes/summary", "value": "EU summary", "context": "contexts/eu"}
        ],
        "relationships": [],
        "files": [
            {"attribute": "blueprints/document/attributes/scan", "files": [{"path": "sample-data/files/scan.png", "filename": "scan.png", "media_type": "image/png"}]},
            {"attribute": "blueprints/document/attributes/evidence", "context": "contexts/eu", "files": [
                {"path": "sample-data/files/spec.pdf", "filename": "spec.pdf", "media_type": "application/pdf"},
                {"path": "sample-data/files/scan.png", "filename": "scan.png", "media_type": "image/png"}
            ]}
        ]
    });
    let bundled = [
        ("sample-data/files/scan.png", PNG_BYTES),
        ("sample-data/files/spec.pdf", PDF_BYTES),
    ];
    let sample = document_sample(valid.clone());
    let pack =
        ValidatedSolutionPack::from_tar_zst(&sample_seed_archive(&sample, &bundled)).unwrap();
    let validated = pack.sample_data().unwrap();
    assert_eq!(validated.files.len(), 2);
    assert_eq!(
        validated.files["sample-data/files/spec.pdf"].filename,
        "spec.pdf"
    );

    let unchanged = document_sample(json!({
        "key": "sample-records/plain",
        "blueprint": "blueprints/document",
        "facts": [{"attribute": "blueprints/document/attributes/title", "value": "Plain"}],
        "relationships": []
    }));
    let plain = crate::solution_pack_sample_data::validate_sample_data(
        &unchanged,
        &BTreeSet::from(["blueprints/document"]),
        &BTreeSet::new(),
        &BTreeSet::new(),
    )
    .unwrap();
    assert!(
        !String::from_utf8(serde_json::to_vec(&plain.declaration).unwrap())
            .unwrap()
            .contains("files"),
        "format-1 samples without files keep their canonical encoding"
    );

    let mutate = |pointer: &str, value: Value| {
        let mut record = valid.clone();
        *record.pointer_mut(pointer).unwrap() = value;
        document_sample(record)
    };
    for (sample, files, expected) in [
        (
            mutate("/facts/2/context", json!("contexts/missing")),
            bundled.to_vec(),
            "undeclared context",
        ),
        (
            mutate(
                "/facts/2/attribute",
                json!("blueprints/document/attributes/internal_note"),
            ),
            bundled.to_vec(),
            "outside the default context",
        ),
        (
            mutate("/files/0/files/0/path", json!("sample-data/files/spec.pdf")),
            bundled.to_vec(),
            "different filenames or media types",
        ),
        (
            mutate(
                "/files/0/files/0",
                json!({"path": "sample-data/files/spec.pdf", "filename": "spec.pdf", "media_type": "application/pdf"}),
            ),
            bundled.to_vec(),
            "not allowed by the file policy",
        ),
        (
            mutate("/files/0/files/0/filename", json!("scan.pdf")),
            bundled.to_vec(),
            "matching extension",
        ),
        (
            document_sample(valid.clone()),
            vec![
                ("sample-data/files/scan.png", PDF_BYTES),
                ("sample-data/files/spec.pdf", PDF_BYTES),
            ],
            "does not match media type",
        ),
        (
            document_sample(valid.clone()),
            vec![
                ("sample-data/files/scan.png", PNG_BYTES),
                ("sample-data/files/spec.pdf", PDF_BYTES),
                ("sample-data/files/unused.pdf", PDF_BYTES),
            ],
            "not attached by any sample record",
        ),
    ] {
        let Err(error) = ValidatedSolutionPack::from_tar_zst(&sample_seed_archive(&sample, &files))
        else {
            panic!("sample was accepted; expected {expected}");
        };
        let error = error.to_string();
        assert!(
            error.contains(expected),
            "{error} does not contain {expected}"
        );
    }
}

#[test]
fn context_mapping_requests_name_declared_contexts_and_distinct_targets() {
    use crate::solution_pack_seeds::{ContextMappingRequest, validate_context_mapping_requests};
    let (manifest, files) = seed_manifest();
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
    let mapping = |key: &str, code: &str| ContextMappingRequest {
        key: key.into(),
        code: code.into(),
    };
    validate_context_mapping_requests(&pack, &[mapping("contexts/pl", "PL")]).unwrap();
    for (mappings, expected) in [
        (
            vec![mapping("contexts/missing", "PL")],
            "unknown context mapping key",
        ),
        (
            vec![mapping("contexts/pl", "PL"), mapping("contexts/eu", "PL")],
            "more than one pack context",
        ),
        (
            vec![mapping("contexts/pl", "P L")],
            "invalid existing context code",
        ),
    ] {
        let error = validate_context_mapping_requests(&pack, &mappings)
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{error}");
    }
}
