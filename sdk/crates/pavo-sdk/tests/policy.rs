//! The rules of `API-POLICY.md` that the compiler does not enforce.

use std::fs;
use std::path::{Path, PathBuf};

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The `.rs` files in `dir` of this crate and in the directories below it (at least one).
fn sources(dir: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut directories = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join(dir)];
    while let Some(dir) = directories.pop() {
        let entries = fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        for path in entries.map(|entry| entry.unwrap().path()) {
            if path.is_dir() {
                directories.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    assert!(!files.is_empty(), "no sources in {dir}");
    files
}

/// Examples share the dependencies of this package, so the compiler would accept a direct `pavo_ui` import.
#[test]
fn examples_use_only_the_sdk() {
    for file in sources("examples") {
        let text = read(&file);
        for upstream in ["pavo_ui", "pavo_engine"] {
            assert!(
                !text.contains(upstream),
                "{} names {upstream}",
                file.display()
            );
        }
    }
}

#[test]
fn upstream_items_are_re_exported_by_name() {
    for file in sources("src") {
        for line in read(&file).lines() {
            assert!(
                !(line.starts_with("pub use ") && line.contains('*')),
                "{}: glob re-export `{line}`",
                file.display()
            );
        }
    }
}

/// An application that takes names of two modules must not have to rename one. The prelude repeats names on purpose.
#[test]
fn no_two_modules_export_the_same_name() {
    let mut names: Vec<(String, String)> = Vec::new();
    for file in sources("src") {
        let module = file.file_name().unwrap().to_string_lossy().into_owned();
        if ["prelude.rs", "lib.rs"].contains(&module.as_str()) {
            continue;
        }
        for line in read(&file).lines() {
            let Some(path) = line.strip_prefix("pub use ") else {
                continue;
            };
            let name = path.trim_end_matches(';').rsplit([':', ' ']).next();
            names.push((name.unwrap().to_owned(), module.clone()));
        }
    }
    names.sort();
    assert!(names.len() > 150, "found only {} names", names.len());
    for pair in names.windows(2) {
        assert_ne!(pair[0].0, pair[1].0, "in {} and {}", pair[0].1, pair[1].1);
    }
}

/// A package outside the workspace cannot inherit the dependency, so it repeats the path from its own directory.
#[test]
fn the_allocation_counter_uses_the_ui_crate_of_the_workspace() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let target = |directory: &str| {
        let directory = root.join(directory);
        let manifest = read(&directory.join("Cargo.toml"));
        let path = manifest
            .lines()
            .find_map(|line| line.strip_prefix("pavo-ui = { path = \""))
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_else(|| panic!("no path of pavo-ui in {}", directory.display()));
        fs::canonicalize(directory.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
    };
    assert_eq!(target("tools/allocations"), target("."));
}

/// Only the pinned toolchain is tested, so it is also the oldest one that the package accepts.
#[test]
fn the_minimum_rust_version_is_the_pinned_toolchain() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let toolchain = read(&root.join("rust-toolchain.toml"));
    let channel = toolchain
        .lines()
        .find_map(|line| line.strip_prefix("channel = "))
        .expect("no channel in rust-toolchain.toml");
    // The version that Cargo read from the manifest of this package, so a missing `rust-version` is empty here.
    assert_eq!(env!("CARGO_PKG_RUST_VERSION"), channel.trim_matches('"'));
}

/// The lints of the workspace do not reach a package outside it, so it repeats this one.
#[test]
fn no_package_may_contain_unsafe_code() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for manifest in ["Cargo.toml", "tools/allocations/Cargo.toml"] {
        let text = read(&root.join(manifest));
        assert!(
            text.lines().any(|line| line == "unsafe_code = \"forbid\""),
            "{manifest} does not forbid `unsafe`"
        );
    }
}

/// `view` only borrows the state, so a table that takes a `Vec` by value copies every row each time the view is built.
#[test]
fn the_table_example_of_the_readme_shares_its_rows() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let readme = read(&root.join("README.md"));
    let section = readme
        .split("### Tables and split panes")
        .nth(1)
        .and_then(|rest| rest.split("\n### ").next())
        .expect("no section about tables");
    assert!(section.contains("Arc::clone(names)"), "copies its rows");
    for copy in ["names.clone()", "names: Vec<String>"] {
        assert!(!section.contains(copy), "`{copy}` copies every row");
    }
}

/// A new version of the SDK, of pavo-ui or of pavo-engine needs a row in the compatibility table.
#[test]
fn the_compatibility_table_names_the_locked_versions() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let lock = read(&root.join("Cargo.lock"));
    let version = |name: &str| {
        let name = format!("name = \"{name}\"");
        lock.lines()
            .skip_while(|line| *line != name)
            .find_map(|line| line.strip_prefix("version = "))
            .unwrap_or_else(|| panic!("no {name} in Cargo.lock"))
            .trim_matches('"')
    };
    let row = format!(
        "| {} | {} | {} | {} |",
        env!("CARGO_PKG_VERSION"),
        version("pavo-ui"),
        version("pavo-engine"),
        env!("CARGO_PKG_RUST_VERSION")
    );
    let policy = read(&root.join("API-POLICY.md"));
    assert!(
        policy.lines().any(|line| line == row),
        "API-POLICY.md does not have the row `{row}`"
    );
}
