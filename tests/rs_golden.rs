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
use std::process::Command;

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

// ------------------------------------------------------------------ T-rs-impls

/// The fixture crate as a git checkout, so the ingest can check `HEAD` and the
/// tracked sources against the index. Returns the checkout and its `HEAD`.
fn fixture_checkout(root: &Path) -> (PathBuf, String) {
    let checkout = root.join("checkout");
    for file in ["Cargo.toml", "src/lib.rs", "src/circle.rs"] {
        let to = checkout.join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(fixture_dir().join(file), to).unwrap();
    }
    let git = |args: &[&str]| -> String {
        let out = Command::new("git")
            .current_dir(&checkout)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
            .env("GIT_COMMITTER_NAME", "fixture")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?} failed");
        String::from_utf8(out.stdout).unwrap()
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "fixture"]);
    let head = git(&["rev-parse", "HEAD"]).trim().to_string();
    (checkout, head)
}

fn kos(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_kos"))
        .args(args)
        .env_remove("KOS_WORKSPACE")
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn ingest_reads_implements_from_a_real_rust_analyzer_index() {
    for scip_file in golden_indexes() {
        let name = scip_file
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let dir = tempfile::tempdir().unwrap();
        let (checkout, head) = fixture_checkout(dir.path());
        let db = dir.path().join("facts.db");
        let log = dir.path().join("index.log");
        fs::write(&log, "rust-analyzer\nindexed 2 files\n").unwrap();
        let p = |path: &Path| path.to_str().unwrap().to_string();

        let (code, ingest_out, err) = kos(&[
            "facts",
            "ingest-scip",
            "--db",
            &p(&db),
            "--repo",
            "rust-impls",
            "--commit",
            &head,
            "--index",
            &p(&scip_file),
            "--log",
            &p(&log),
            "--checkout",
            &p(&checkout),
        ]);
        assert_eq!(code, 0, "{name}: the ingest was refused: {err}");

        // The index carries no relationship, so the implementer comes from the
        // trait-impl symbol `circle/impl#[Circle][Shape]area().`.
        let (code, out, err) = kos(&["facts", "impls", "--db", &p(&db), "Shape#"]);
        assert_eq!(code, 0, "{name}: facts impls failed: {err}");
        assert!(
            out.lines().any(|l| l.ends_with("circle/Circle#")),
            "{name}: Shape# should list Circle# as an implementer; got {out:?}"
        );

        // The derived facts are not compiler grade. A reader that knows only
        // `prov/grade` finds them under the lower grade and none under
        // `compiler`.
        let (code, out, err) = kos(&["facts", "as-of", "--db", &p(&db), "--at", "1", "--json"]);
        assert_eq!(code, 0, "{name}: as-of failed: {err}");
        let rows: Vec<Value> = out
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let str_of = |v: &Value, k: &str| v[k].as_str().unwrap().to_string();
        let with_grade = |grade: &str| -> Vec<String> {
            rows.iter()
                .filter(|r| str_of(r, "a") == "prov/grade" && str_of(r, "v") == grade)
                .map(|r| str_of(r, "e"))
                .collect()
        };
        let derived = with_grade("derived-from-symbols");
        assert_eq!(
            derived,
            vec!["load/rust-impls@1/implements".to_string()],
            "{name}: one load entity holds the lower grade"
        );
        assert_eq!(
            with_grade("compiler"),
            vec!["load/rust-impls@1".to_string()],
            "{name}: the compiler load stays on its own entity"
        );
        // The lower-grade entity says which facts it grades; the compiler one
        // names none of them.
        let covers = |entity: &str| -> Vec<String> {
            rows.iter()
                .filter(|r| str_of(r, "e") == entity && str_of(r, "a") == "prov/attribute")
                .map(|r| str_of(r, "v"))
                .collect()
        };
        assert_eq!(covers(&derived[0]), vec!["code/implements".to_string()]);
        assert!(
            covers("load/rust-impls@1").is_empty(),
            "{name}: the compiler load must not claim code/implements"
        );
        assert!(
            ingest_out.contains("implements: derived=1 "),
            "{name}: the ingest output should report the derived count; got {ingest_out:?}"
        );
    }
}
