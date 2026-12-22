//! Inspect Cargo's resolved graph, including optional and target-specific edges.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn tree(args: &[&str]) -> Result<String> {
    let output = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["tree", "--locked", "--offline", "--format", "{p}"])
        .args(["--color", "never", "--all-features", "--target", "all"])
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "cargo tree {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

#[test]
fn workspace_edges_follow_layer_boundaries() -> Result<()> {
    const CORE: &str = "window-core";
    const MACOS: &str = "window-macos";
    const UI: &str = "window-ui";
    let expected = BTreeMap::from([
        (CORE, BTreeSet::new()),
        (MACOS, BTreeSet::from([CORE])),
        (UI, BTreeSet::from([CORE, MACOS])),
        ("window-studio", BTreeSet::from([CORE, MACOS, UI])),
        ("window-tools", BTreeSet::from([CORE, MACOS])),
    ]);

    // Cargo filters workspace packages itself. Depth zero identifies each
    // member and depth one identifies its direct dependencies. Keep repeated
    // subtrees so a member seen earlier as a dependency is still inspected.
    let graph = tree(&[
        "--workspace",
        "--depth",
        "workspace",
        "--prefix",
        "depth",
        "--no-dedupe",
    ])?;
    let mut actual = BTreeMap::new();
    let mut current = None;
    for token in graph
        .lines()
        .filter_map(|line| line.split_whitespace().next())
    {
        let name = token.trim_start_matches(|c: char| c.is_ascii_digit());
        match &token[..token.len() - name.len()] {
            "0" => current = Some(actual.entry(name).or_insert_with(BTreeSet::new)),
            "1" => {
                current
                    .as_mut()
                    .ok_or("dependency without a workspace root")?
                    .insert(name);
            }
            _ => {}
        }
    }
    assert_eq!(actual, expected, "workspace dependency boundaries changed");
    Ok(())
}

#[test]
fn the_core_depends_on_nothing() -> Result<()> {
    let graph = tree(&["-p", "window-core", "--prefix", "none"])?;
    let packages: BTreeSet<_> = graph
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(packages, BTreeSet::from(["window-core"]), "{graph}");
    Ok(())
}

#[test]
fn no_package_builds_foreign_code() -> Result<()> {
    // Everything is Rust: the only native code is what macOS itself provides.
    let graph = tree(&["--workspace", "--prefix", "none"])?;
    for name in graph
        .lines()
        .filter_map(|line| line.split_whitespace().next())
    {
        assert!(
            !name.ends_with("-sys") && !["cc", "cmake", "bindgen"].contains(&name),
            "{name} is not pure Rust\n{graph}"
        );
    }
    Ok(())
}
