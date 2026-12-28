//! Random changes of a large configuration: whatever they are, nothing gets
//! lost and nothing is half done. For others than usual, or more of them:
//! `SEED=7 ROUNDS=1000 cargo test random_changes`.
use super::whole_tree::{paths, RICH};
use super::*;
use crate::cli::tokenize::tokenize;
use crate::config::commands::diff_commands;
use crate::config::param::ParamType;
use crate::config::schema::{walk, Next};
use crate::config::text::{from_text, to_text};

/// Values to choose from; each type takes those that are valid for it.
const VALUES: &str = "\
    0 1 2 10 20 50 64 600 1400 1500 4094 65535 10-19 10,20-30 1-4094 0.0.0.0/0 ::/0 \
    10.0.0.0/8 10.0.0.1/24 192.168.1.1/24 192.168.1.0/24 192.168.1.0/25 192.168.1.77 \
    192.168.1.1 10.0.0.1 10.0.0.255 !10.0.0.0/8 fd00::1/64 fd00::/64 fd00::5 ::/64 \
    2001:db8::1 dhcp dhcpv6 eth0 eth1 eth2 eth0.10 eth1.20 lan1 br0 br0.10 br1 wlan0 wlan1 radio0 radio1 pppoe0 \
    wg0 wg1 LAN WAN LOCAL A !A a-host example.com 10/minute 2026-12-31 08:00 \
    Monday,Friday 52:54:00:00:00:0a AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA= \
    root@host net.ipv4.tcp_fin_timeout UA auto 36";
const TEXT: &str = "it's \"so\" \\ {";

/// Numbers that are the same in every run.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(0x9e37_79b9_7f4a_7c15_u64.wrapping_mul(seed))
    }

    pub fn below(&mut self, n: usize) -> usize {
        // xorshift
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % n
    }

    pub fn one<T: Clone>(&mut self, of: &[T]) -> Option<T> {
        (!of.is_empty()).then(|| of[self.below(of.len())].clone())
    }

    fn value(&mut self, ty: ParamType) -> Option<String> {
        let words = ty.help().iter().map(|(word, _)| *word);
        let all = VALUES.split_whitespace().chain([TEXT]).chain(words);
        let fits: Vec<&str> = all.filter(|v| ty.matches(v)).collect();
        self.one(&fits).map(String::from)
    }

    /// Something that could be set. Prefers what is there already.
    fn path(&mut self, tree: &Node) -> Option<Vec<String>> {
        let mut path: Vec<String> = Vec::new();
        loop {
            let words: Vec<&str> = path.iter().map(String::as_str).collect();
            let w = walk(REGISTRY.parts.tree, &words, false).unwrap();
            if w.settable && (matches!(w.next, Next::End) || self.below(4) == 0) {
                return Some(path);
            }
            let known = tree.at(&path).map_or(Vec::new(), |n| n.names().collect());
            let known = self.one(&known).filter(|_| self.below(3) > 0);
            path.push(match (known, w.next) {
                (Some(known), _) => known.into(),
                (_, Next::Children(children)) => self.one(children)?.name.into(),
                (_, Next::Value(_, ty)) => self.value(ty)?,
                (_, Next::End) => return None,
            });
        }
    }

    fn change(&mut self, tree: &mut Node) {
        let schemas = REGISTRY.parts.tree;
        if self.below(3) == 0 {
            if let Some(path) = self.one(&paths(tree, &[])) {
                tree.delete(schemas, &path);
            }
        } else if let Some(path) = self.path(tree) {
            let words: Vec<&str> = path.iter().map(String::as_str).collect();
            tree.set(&walk(schemas, &words, false).unwrap());
            if self.below(8) == 0 {
                tree.set_comment(&path[..1], "it's \"so\"");
            }
        }
    }
}

/// What `set`, `delete` and `comment` lines make of a tree.
fn follow(tree: &mut Node, lines: &str) {
    let schemas = REGISTRY.parts.tree;
    for line in lines.lines() {
        let words = tokenize(line);
        let mut words: Vec<&str> = words.iter().map(String::as_str).collect();
        let verb = words.remove(0);
        let text = (verb == "comment").then(|| words.pop().unwrap());
        let w = walk(schemas, &words, true).unwrap_or_else(|e| panic!("{line}: {e}"));
        let done = match verb {
            "set" => tree.set(&w),
            "delete" => tree.delete(schemas, &w.path),
            _ => tree.set_comment(&w.path, text.unwrap()),
        };
        assert!(done, "{line}");
    }
}

pub fn seed_and_rounds() -> (u64, u64) {
    let number = |name, default| std::env::var(name).map_or(default, |s| s.parse().unwrap());
    (number("SEED", 1), number("ROUNDS", 60))
}

#[test]
fn random_changes() {
    let Some(mut r) = zone_rig() else { return };
    fs::create_dir_all(r.env.paths.etc.join("dropbear")).unwrap();
    RICH.lines().for_each(|line| drop(r.ok(line)));
    r.ok("commit");
    let schemas = REGISTRY.parts.tree;
    let (seed, rounds) = seed_and_rounds();
    let mut dice = Dice::new(seed);
    let files = |r: &Rig| -> Vec<_> {
        let names = r.system().file_names().map(|n| r.system().place(n));
        names.map(|p| fs::read(p).ok()).collect()
    };
    let start = r.system().running().unwrap();
    let mut applied = 0;
    for round in 0..rounds {
        let base = r.system().running().unwrap();
        let mut new = if round % 25 == 0 {
            start.clone()
        } else {
            base.clone()
        };
        for _ in 0..=dice.below(4) {
            dice.change(&mut new);
        }
        let place = format!(
            "seed {seed} round {round}:\n{}",
            diff_commands(schemas, &base, &new)
        );
        assert_eq!(
            from_text(schemas, &to_text(schemas, &new)).as_ref(),
            Ok(&new),
            "{place}"
        );
        let mut followed = base.clone();
        follow(&mut followed, &diff_commands(schemas, &base, &new));
        assert_eq!(followed, new, "{place}");

        let before = files(&r);
        match r.system().commit(&base, &new, None, "") {
            Ok(_) => {
                applied += 1;
                let now = r.system().running().unwrap();
                let (again, _) = r.system().prepare(&now, &now).unwrap();
                assert!(again.is_empty(), "{place}a second commit changes files");
            }
            Err(e) => {
                assert!(files(&r) == before, "{place}{e}");
                assert_eq!(r.system().running().unwrap(), base, "{place}{e}");
            }
        }
    }
    assert!(applied > rounds / 4);
}
