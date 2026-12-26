//! The recipes of the documentation work with the factory configuration.
use super::*;

const RECIPES: &str = include_str!("../../../../docs/recipes.md");

/// Title and commands of each recipe, for the ports of `NETWORK`.
fn recipes() -> Vec<(String, Vec<String>)> {
    let sections = RECIPES.split("\n## ").skip(1);
    let commands = |text: &str| {
        let lines = swapped(text);
        let lines = lines.lines().map(String::from);
        lines
            .filter(|l| l.starts_with("set ") || l.starts_with("delete "))
            .collect()
    };
    sections
        .map(|s| (s.lines().next().unwrap().to_string(), commands(s)))
        .collect()
}

#[test]
fn recipes_work_without_a_warning() {
    let recipes = recipes();
    assert!(recipes.len() > 10);
    let find = |title: &str| &recipes.iter().find(|(t, _)| t == title).unwrap().1;
    for (title, lines) in &recipes {
        let Some(mut r) = default_rig() else { return };
        fs::create_dir_all(r.env.paths.etc.join("dropbear")).unwrap();
        if title == "Flow offloading" {
            find("Firewall zones").iter().for_each(|l| {
                r.ok(l);
            });
        }
        assert!(!lines.is_empty(), "{title}");
        for line in lines {
            r.ok(line);
        }
        assert_eq!(r.ok("commit"), "", "{title}");
    }
}
