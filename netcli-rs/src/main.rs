//! NetCLI: one configuration tree and a command line for OpenWrt. How the parts
//! fit together: `ARCHITECTURE.md`.
mod app;
mod apply;
mod cli;
mod commands;
mod config;
mod console;
mod features;
mod login;
mod output;
mod registry;
mod session;
mod show;
mod system;
mod uci;

fn main() -> std::process::ExitCode {
    app::run()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    /// From the lowest layer to the highest. Each only uses those before it.
    const LAYERS: [&str; 14] = [
        "output", "system", "config", "cli", "show", "uci", "apply", "commands", "registry",
        "session", "features", "login", "console", "app",
    ];

    fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => sources(&path, found),
                false => found.push(path),
            }
        }
    }

    /// The code of all files without their tests, by path.
    fn code() -> Vec<(String, String)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        sources(&root, &mut files);
        let place = |f: &PathBuf| {
            f.strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .into_owned()
        };
        let tests = ["tests", "test_rig.rs", "sample.rs", "main.rs"];
        files.retain(|f| !tests.iter().any(|t| place(f).contains(t)));
        files.retain(|f| f.extension().is_some_and(|e| e == "rs"));
        let read = |f: &PathBuf| {
            let text = fs::read_to_string(f).unwrap();
            let end = text.find("mod tests {");
            (place(f), text[..end.unwrap_or(text.len())].to_string())
        };
        files.iter().map(read).collect()
    }

    /// The first word behind each `prefix`.
    fn used<'a>(code: &'a str, prefix: &'a str) -> impl Iterator<Item = &'a str> {
        code.split(prefix).skip(1).map(|rest| {
            let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_');
            &rest[..end.unwrap_or(rest.len())]
        })
    }

    #[test]
    fn no_layer_uses_a_higher_one() {
        let level = |name: &str| LAYERS.iter().position(|l| *l == name);
        for (place, code) in code() {
            let own = place.split(['/', '.']).next().unwrap();
            let own = level(own).unwrap_or_else(|| panic!("{place} is in no layer"));
            for used in used(&code, "crate::") {
                assert!(level(used) <= Some(own), "{place} uses {used}");
            }
        }
    }

    #[test]
    fn features_only_share_the_interfaces() {
        for (place, code) in code() {
            if !place.starts_with("features/") || place == "features/mod.rs" {
                continue;
            }
            for used in used(&code, "crate::features::") {
                assert_eq!(used, "interfaces", "{place}");
            }
        }
    }

    #[test]
    fn features_of_cargo_are_only_known_in_the_list_of_features() {
        for (place, code) in code() {
            let mut optional = code.split("feature = \"").skip(1);
            let known = |f: &str| f.starts_with("test-hooks");
            assert!(place == "features/mod.rs" || optional.all(known), "{place}");
        }
    }
}
