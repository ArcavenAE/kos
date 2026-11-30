//! The golden Rust index (aae-orc-sgnm6, T-rs-check, design
//! `docs/design/code-graph-other-languages.md` section 3).
//!
//! `.github/workflows/rust-index-golden.yml` indexes `tests/fixtures/rust-impls`
//! with rust-analyzer on a hosted runner, at 1.99.1 and at stable. The index
//! bytes are committed as `ra-1.99.1.scip` and `ra-stable-<version>.scip`
//! beside the crate, each with a sidecar `.json` that records the run. These
//! tests read the committed files only; no indexer runs here.

use std::fs;
use std::path::{Path, PathBuf};

use protobuf::Message;
use scip::types::Index;
use serde_json::Value;

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rust-impls")
}

/// The golden index files: `ra-1.99.1.scip` and the one `ra-stable-*.scip`.
fn golden_indexes() -> Vec<PathBuf> {
    let dir = fixture_dir();
    assert!(
        dir.is_dir(),
        "the golden Rust index needs the fixture directory {}",
        dir.display()
    );
    let pinned = dir.join("ra-1.99.1.scip");
    assert!(
        pinned.is_file(),
        "the golden index for rust-analyzer 1.99.1 is missing: {}",
        pinned.display()
    );
    let mut stable: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            name.starts_with("ra-stable-") && name.ends_with(".scip")
        })
        .collect();
    assert_eq!(
        stable.len(),
        1,
        "exactly one golden index for stable rust-analyzer is expected, found {stable:?}"
    );
    let mut all = vec![pinned];
    all.append(&mut stable);
    all
}

/// (all relationships, `is_implementation` ones, those on a document's own
/// symbols) as the raw index holds them.
fn counts(index: &Index) -> (u64, u64, u64) {
    let (mut total, mut implementation, mut in_documents) = (0, 0, 0);
    let documents = index.documents.iter().flat_map(|d| d.symbols.iter());
    for (own, info) in documents
        .map(|s| (true, s))
        .chain(index.external_symbols.iter().map(|s| (false, s)))
    {
        for relationship in &info.relationships {
            total += 1;
            if relationship.is_implementation {
                implementation += 1;
                if own {
                    in_documents += 1;
                }
            }
        }
    }
    (total, implementation, in_documents)
}

fn text<'a>(sidecar: &'a Value, key: &str, file: &Path) -> &'a str {
    sidecar[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| panic!("{} records no non-empty `{key}`", file.display()))
}

fn number(sidecar: &Value, key: &str, file: &Path) -> u64 {
    sidecar[key]
        .as_u64()
        .unwrap_or_else(|| panic!("{} records no number `{key}`", file.display()))
}

#[test]
fn the_golden_rust_index_records_its_indexer_name_and_version() {
    for scip_file in golden_indexes() {
        let name = scip_file
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();

        let bytes = fs::read(&scip_file).unwrap();
        let index = Index::parse_from_bytes(&bytes)
            .unwrap_or_else(|e| panic!("{name} is not a SCIP index: {e}"));
        let tool = &index.metadata.tool_info;
        assert_eq!(
            tool.name, "rust-analyzer",
            "{name}: the index names its indexer as {:?}",
            tool.name
        );
        assert!(
            !tool.version.trim().is_empty(),
            "{name}: the index records no indexer version"
        );
        assert!(
            !index.documents.is_empty(),
            "{name}: the index holds no documents"
        );

        let sidecar_file = scip_file.with_extension("json");
        let sidecar: Value = serde_json::from_str(
            &fs::read_to_string(&sidecar_file)
                .unwrap_or_else(|e| panic!("{name}: no sidecar {}: {e}", sidecar_file.display())),
        )
        .unwrap_or_else(|e| panic!("{} is not JSON: {e}", sidecar_file.display()));

        text(&sidecar, "run_id", &sidecar_file);
        let head = text(&sidecar, "head_sha", &sidecar_file);
        assert!(
            head.len() == 40 && head.bytes().all(|b| b.is_ascii_hexdigit()),
            "{}: head_sha {head:?} is not a 40-character hex sha",
            sidecar_file.display()
        );
        text(&sidecar, "rust_analyzer_version", &sidecar_file);
        assert!(
            sidecar["rust_src_present"].is_boolean(),
            "{} records no true or false `rust_src_present`",
            sidecar_file.display()
        );

        // The sidecar must say what the committed bytes say.
        assert_eq!(
            text(&sidecar, "index_tool_name", &sidecar_file),
            tool.name,
            "{name}: the sidecar and the index name different indexers"
        );
        assert_eq!(
            text(&sidecar, "index_tool_version", &sidecar_file),
            tool.version,
            "{name}: the sidecar and the index record different indexer versions"
        );
        let (total, implementation, in_documents) = counts(&index);
        assert_eq!(
            number(&sidecar, "total_relationships", &sidecar_file),
            total,
            "{name}: the sidecar's relationship total is not the index's"
        );
        assert_eq!(
            number(&sidecar, "is_implementation", &sidecar_file),
            implementation,
            "{name}: the sidecar's is_implementation count is not the index's"
        );
        assert_eq!(
            number(&sidecar, "is_implementation_in_documents", &sidecar_file),
            in_documents,
            "{name}: the sidecar's in-document is_implementation count is not the index's"
        );
    }
}

/// `kos facts ingest-scip` refuses a rust-analyzer index that names no symbol
/// from `std`, since that is how a sysroot that did not load shows. The
/// golden indexes must pass that check, so each names one.
#[test]
fn the_golden_rust_indexes_name_a_symbol_from_std() {
    for scip_file in golden_indexes() {
        let name = scip_file
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let index = Index::parse_from_bytes(&fs::read(&scip_file).unwrap())
            .unwrap_or_else(|e| panic!("{name} is not a SCIP index: {e}"));
        // A SCIP symbol reads `<scheme> <manager> <package> <version> <descriptors>`.
        let in_std = |symbol: &str| symbol.split(' ').nth(2) == Some("std");
        let named = index.documents.iter().any(|d| {
            d.occurrences.iter().any(|o| in_std(&o.symbol))
                || d.symbols.iter().any(|s| in_std(&s.symbol))
        });
        assert!(
            named,
            "{name}: the index names no symbol from std, so kos facts ingest-scip refuses it"
        );
    }
}
