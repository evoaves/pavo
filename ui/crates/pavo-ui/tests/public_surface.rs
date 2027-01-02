//! What pavo-ui makes public of itself and of pavo-engine.

use std::fs;
use std::path::Path;

/// The functions that are re-exported. Any other name in lower case would be a module.
const FUNCTIONS: [&str; 8] = [
    "run",
    "run_on_canvas",
    "stop_on_canvas",
    "decode_png",
    "decode_jpeg",
    "decode_jpeg_upright",
    "claim",
    "check_link",
];

fn source(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(name);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Re-exporting the crate, one of its modules or a glob would make every change of the engine a change of pavo-ui.
#[test]
fn engine_items_are_re_exported_by_name() {
    let lib = source("lib.rs");
    assert!(
        !lib.contains("pub use pavo_engine"),
        "lib.rs re-exports the engine itself"
    );
    let engine = source("engine.rs");
    let code: String = engine
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let uses: Vec<&str> = code
        .split("pub use ")
        .skip(1)
        .filter_map(|rest| rest.split(';').next())
        .collect();
    assert!(!uses.is_empty(), "engine.rs re-exports nothing");
    for item in uses {
        assert!(item.starts_with("pavo_engine::"), "`{item}`");
        assert!(!item.contains('*'), "glob: `{item}`");
        let names = item
            .rsplit("::")
            .next()
            .unwrap_or(item)
            .trim_matches(['{', '}']);
        for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            assert!(
                name.starts_with(char::is_uppercase) || FUNCTIONS.contains(&name),
                "`{name}` in `{item}` is not a type, a constant or a known function"
            );
        }
    }
}

/// These modules hold the machinery of a frame. They stay reachable for the tests of this crate, but are not API.
#[test]
fn internal_modules_are_hidden_from_the_documentation() {
    let lib = source("lib.rs");
    for module in ["capture", "invalidation", "paint"] {
        assert!(
            lib.contains(&format!("#[doc(hidden)]\npub mod {module};")),
            "`{module}` is documented as API"
        );
    }
}
