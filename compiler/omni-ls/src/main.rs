//! omni-ls: Language server for the Omni compiler.
//!
//! Provides IDE-style navigation over Omni source: go-to-definition and
//! symbol listing. It is built on the same frontend (`omni-parse`) and name
//! resolution (`omni-names`) used by the compiler, so its answers agree with
//! what the compiler binds. This replaces the earlier TODO-stub entry point.

use std::env;
use std::fs;
use std::path::Path;
use std::process;

use omni_names::{DefId, ResolveError, Resolver};
use omni_parse::Parser;

fn main() {
    let args: Vec<String> = env::args().collect();
    if let Err(e) = run(&args) {
        eprintln!("omni-ls error: {e}");
        process::exit(1);
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let command = args
        .get(1)
        .ok_or_else(|| "usage: omni-ls <navigate|symbols> <FILE> [OFFSET]".to_string())?;
    match command.as_str() {
        "navigate" => {
            let path = args.get(2).ok_or_else(|| "navigate requires <FILE>".to_string())?;
            let offset: usize = args
                .get(3)
                .ok_or_else(|| "navigate requires <OFFSET>".to_string())?
                .parse()
                .map_err(|e| format!("invalid offset: {e}"))?;
            navigate(Path::new(path), offset)
        }
        "symbols" => {
            let path = args.get(2).ok_or_else(|| "symbols requires <FILE>".to_string())?;
            symbols(Path::new(path))
        }
        other => Err(format!("unknown command `{other}`; expected navigate|symbols")),
    }
}

/// Load and resolve a source file, returning its text plus resolved names.
fn load_and_resolve(path: &Path) -> Result<(String, omni_names::ResolvedNames), String> {
    let source = fs::read_to_string(path).map_err(|e| format!("cannot read {path:?}: {e}"))?;
    let mut parser = Parser::from_source(&source);
    let parsed = parser.parse_source();
    if !parsed.is_ok() {
        let msgs: Vec<String> = parsed.diagnostics.iter().map(|d| d.message.clone()).collect();
        return Err(format!("parse errors in {path:?}: {}", msgs.join("; ")));
    }
    let syntax = parsed.syntax();
    let mut resolver = Resolver::new(0, 0);
    let resolved = resolver.resolve_source(&syntax).map_err(|errors| {
        let msgs: Vec<String> = errors
            .iter()
            .map(|e| match e {
                ResolveError::UnresolvedName { name, .. } => format!("unresolved name `{name}`"),
                ResolveError::ShadowingViolation { name, .. } => {
                    format!("shadowing violation: `{name}`")
                }
                ResolveError::ProhibitedIdentifier { name } => {
                    format!("prohibited identifier: `{name}`")
                }
            })
            .collect::<Vec<_>>();
        format!("name resolution errors in {path:?}: {}", msgs.join("; "))
    })?;
    Ok((source, resolved))
}

/// Convert a byte offset into a 1-based (line, column) pair.
fn line_col(source: &str, byte: usize) -> (usize, usize) {
    let mut line = 1usize;
    let mut col = 1usize;
    for (i, ch) in source.char_indices() {
        if i >= byte {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

/// Go to definition: report where the symbol at `offset` is defined.
fn navigate(path: &Path, offset: usize) -> Result<(), String> {
    let (source, resolved) = load_and_resolve(path)?;
    let off = u32::try_from(offset).map_err(|_| "offset exceeds u32 range".to_string())?;

    // Reverse index: definition id -> its defining start byte.
    let def_start_for_id: std::collections::HashMap<DefId, u32> =
        resolved.definitions.iter().map(|(start, id)| (*id, *start)).collect();

    // A cursor on a definition names the definition itself.
    if let Some(def_id) = resolved.definitions.get(&off) {
        let name = resolved.names.get(def_id).map(|s| s.as_str()).unwrap_or("<symbol>");
        let start = def_start_for_id[def_id] as usize;
        let (line, col) = line_col(&source, start);
        println!("{name} defined at {}:{line}:{col}", path.display());
        return Ok(());
    }

    // A cursor on a reference resolves to its definition.
    if let Some(def_id) = resolved.references.get(&off) {
        let name = resolved.names.get(def_id).map(|s| s.as_str()).unwrap_or("<symbol>");
        let Some(&start) = def_start_for_id.get(def_id) else {
            return Err(format!("reference `{name}` at byte {offset} has no definition"));
        };
        let (line, col) = line_col(&source, start as usize);
        println!("{name} references definition at {}:{line}:{col}", path.display());
        return Ok(());
    }

    Err(format!("no symbol at byte offset {offset} in {path:?}"))
}

/// List every definition in a source file with its location.
fn symbols(path: &Path) -> Result<(), String> {
    let (source, resolved) = load_and_resolve(path)?;
    let mut entries: Vec<(u32, DefId)> =
        resolved.definitions.iter().map(|(start, id)| (*start, *id)).collect();
    entries.sort_by_key(|(start, _)| *start);
    for (start, id) in entries {
        let name = resolved.names.get(&id).map(|s| s.as_str()).unwrap_or("<symbol>");
        let (line, col) = line_col(&source, start as usize);
        println!("{line}:{col} {name}");
    }
    Ok(())
}
