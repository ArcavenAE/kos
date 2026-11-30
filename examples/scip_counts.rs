//! Print what a SCIP index says about its indexer and its relationships, as
//! one JSON object: the tool name and version from the metadata, the count of
//! all relationships, the count of those marked `is_implementation`, and the
//! count of those marked so on a document's own symbols (the only place
//! `kos facts ingest-scip` reads them).
//!
//! usage: cargo run --example scip_counts -- <index.scip>
//!
//! The golden Rust index workflow uses it to write the sidecar beside each
//! committed index, and `tests/rs_golden.rs` recomputes the same counts.

use std::process::ExitCode;

use protobuf::Message;
use scip::types::Index;

fn main() -> ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: scip_counts <index.scip>");
        return ExitCode::from(2);
    };
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) => {
            eprintln!("scip_counts: cannot read {path}: {e}");
            return ExitCode::from(2);
        }
    };
    let index = match Index::parse_from_bytes(&bytes) {
        Ok(index) => index,
        Err(e) => {
            eprintln!("scip_counts: {path} is not a SCIP index: {e}");
            return ExitCode::from(2);
        }
    };
    let (mut total, mut implementation, mut in_documents) = (0usize, 0usize, 0usize);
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
    let tool = &index.metadata.tool_info;
    let out = serde_json::json!({
        "index_tool_name": tool.name,
        "index_tool_version": tool.version,
        "total_relationships": total,
        "is_implementation": implementation,
        "is_implementation_in_documents": in_documents,
    });
    println!("{out}");
    ExitCode::SUCCESS
}
