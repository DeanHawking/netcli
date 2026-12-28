//! A feature that only exists here. It has one of everything, and proves that a
//! feature can be added without changing the core.
use super::interfaces::{check_port, device};
use super::FEATURES;
use crate::apply::tests::*;
use crate::apply::{Need, Outcome, Service};
use crate::cli::command::{command, Call, Command, Token};
use crate::config::file;
use crate::config::param::{CustomType, ParamType};
use crate::config::schema::{flag, leaf, multi, node, tag, Schema};
use crate::config::tree::{instances, value, values, Node};
use crate::output::Done;
use crate::registry::{Feature, Registry};
use crate::uci::{owned, Edits, Import, Options, Package, Present, Section, Settings};
use std::sync::LazyLock;

/// What Tab offers comes from the configuration.
const NAME: ParamType = ParamType::Custom(&CustomType {
    is_valid: |s| s.len() < 9,
    help: &[("<name>", "Name of a sample")],
    names: Some(|_, tree| {
        let all = instances(tree, "sample name");
        all.iter().map(|(name, _)| name.to_string()).collect()
    }),
});

const TREE: &[Schema] = &[
    node(
        "sample",
        "A node of its own",
        &[tag(
            "name",
            "One sample",
            NAME,
            &[
                flag("disable", "Switch it off"),
                leaf("interface", "Where", ParamType::InterfaceName),
                multi("tag", "What", ParamType::Label),
            ],
        )],
    ),
    node(
        "service",
        "Others have it, too",
        &[leaf("sample", "Which one to use", NAME)],
    ),
];

const COMMANDS: &[Command] = &[command!(
    ["show" "sample" SAMPLE_NAME],
    "Show a sample",
    Run(show)
)];

const SAMPLE_NAME: Token = Token::Param {
    name: "name",
    ty: NAME,
};

fn show(c: &Call) -> Done {
    Ok(format!("this is {}\n", c.param("name")))
}

fn translate(e: &mut Edits, _: &[Section], tree: &Node) -> Result<(), String> {
    let mut wanted = Vec::new();
    for (name, config) in instances(tree, "sample name") {
        let fail = |why: String| format!("[sample name {name}] {why}");
        let port = value(config, "interface");
        let port = port.ok_or_else(|| fail("'interface' must be set".into()))?;
        check_port(tree, port).map_err(fail)?;
        wanted.push(owned(
            format!("netcli_{name}"),
            "queue",
            &[
                ("interface", &[&device(tree, port)]),
                ("tag", &values(config, "tag")),
            ],
        ));
    }
    e.replace_all(Section::marked, &wanted);
    Ok(())
}

fn advice(outcome: &Outcome) -> Vec<String> {
    let tree = outcome.new;
    let used = value(tree, "service sample");
    let all = instances(tree, "sample name").into_iter();
    all.filter(|(name, _)| used != Some(name))
        .map(|(name, _)| format!("sample {name} is not used"))
        .collect()
}

fn import(present: &Present, into: &mut Import) {
    for s in present.sections("sample") {
        let o = Options::of(s);
        let mut settings = Settings::default();
        for tag in o.all("tag") {
            settings.add(&format!("sample name {} tag", s.id), tag);
        }
        match into.set(&settings) {
            Ok(()) => into.notes.keep_rest("sample", &o),
            Err(why) => into.notes.keep("sample", s, &why),
        }
    }
}

const FEATURE: Feature = Feature {
    commands: COMMANDS,
    tree: TREE,
    packages: &[Package::new("sample", &["tag"], translate)],
    services: &[Service::new("sample", &["sample"])],
    needs: &[Need {
        node: "sample",
        file: "etc/init.d/sample",
        package: "sample-scripts",
        reboot: false,
    }],
    advice,
    import,
    ..Feature::NONE
};

static WITH_SAMPLE: LazyLock<Registry> = LazyLock::new(|| {
    let mut features = Vec::from_iter(FEATURES);
    features.push(&FEATURE);
    Registry::new(&features)
});

fn install(r: &Rig) {
    fs::write(r.env.paths.etc.join("init.d/sample"), "").unwrap();
}

/// The files of a rig with the feature, its package installed.
fn sample_rig() -> Option<Rig> {
    let r = rig_of(&WITH_SAMPLE)?;
    install(&r);
    Some(r.booted())
}

#[test]
fn a_feature_takes_part_in_a_commit() {
    let Some(mut r) = sample_rig() else { return };
    let file = r.env.paths.uci("sample");
    r.ok("set interfaces ethernet eth0 mtu 1400");
    r.ok("commit");
    assert!(!file.exists(), "nothing of the feature is set");
    assert!(!r.log().iter().any(|l| l.contains("sample")));

    r.ok("set sample name a tag x");
    let out = r.err("commit");
    assert!(out.contains("[sample name a] 'interface' must be set"));
    r.ok("set sample name a interface eth0");
    assert!(r.ok("commit").contains("sample a is not used"));
    assert!(r.log().iter().any(|l| l.contains("sample")));
    assert_eq!(r.uci("sample", "netcli_a", "interface"), "eth0");
    assert!(r.file("sample").contains("list tag 'x'"));

    // a node of the feature within one that others have
    r.ok("set service sample a");
    r.ok("set service ssh port 22");
    assert!(!r.ok("commit").contains("not used"));
    assert!(r.ok("show service").contains("sample a"));

    r.ok("save");
    fs::remove_file(&file).unwrap();
    r.reboot();
    assert_eq!(r.uci("sample", "netcli_a", "interface"), "eth0");
}

#[test]
fn a_feature_imports_its_file() {
    let Some(r) = rig_of(&WITH_SAMPLE) else {
        return;
    };
    fs::remove_file(r.env.paths.boot_file()).unwrap();
    let text = "config queue 'a'\n\tlist tag 'x'\n\toption odd '1'\n\nconfig queue 'too_long_a_name'\n\toption tag 'y'\n";
    fs::write(r.env.paths.uci("sample"), text).unwrap();
    install(&r);
    let mut r = r;
    r.ok("configure");
    let out = r.ok("import configuration");
    assert!(out.contains("sample.a: odd\n"), "{out}");
    assert!(out.contains("sample.too_long_a_name: "), "{out}");
    // 'interface' is missing
    assert!(out.contains("until you correct it"), "{out}");
    assert!(r
        .ok("compare commands")
        .contains("set sample name a tag 'x'"));
    assert_eq!(r.file("sample"), text);
}

#[test]
fn a_feature_is_undone_with_the_rest() {
    let Some(mut r) = sample_rig() else { return };
    let file = |r: &Rig| fs::read_to_string(r.env.paths.uci("sample")).unwrap_or_default();
    r.ok("set sample name a interface eth0");
    r.fake.reload_fails.store(true, Ordering::SeqCst);
    r.err("commit");
    assert_eq!(file(&r), "", "a failed commit");
    r.fake.reload_fails.store(false, Ordering::SeqCst);
    r.ok("commit-confirm 1");
    assert!(file(&r).contains("eth0"));
    r.expire_timer();
    assert_eq!(file(&r), "", "a commit that nobody confirmed");
}

#[test]
fn a_feature_without_its_package_is_refused() {
    let Some(r) = rig_of(&WITH_SAMPLE) else {
        return;
    };
    let mut r = r.booted();
    r.ok("set sample name a interface eth0");
    let out = r.err("commit");
    assert!(out.contains("apk add sample-scripts"), "{out}");
    assert!(!out.contains("reboot"));
    install(&r);
    r.ok("commit");
}

#[test]
fn commands_and_names_of_a_feature() {
    let Some(mut r) = sample_rig() else { return };
    r.ok("set sample name b interface eth0");
    assert_eq!(r.ok("run show sample b"), "this is b\n");
    let offered = |r: &Rig, line: &str| {
        let (_, entries) = r.session.entries_at(&r.env, line);
        entries.into_iter().map(|e| e.label).collect::<Vec<_>>()
    };
    assert_eq!(offered(&r, "set service sample "), ["<name>", "b"]);
    assert_eq!(offered(&r, "run show sample "), ["<name>", "b"]);
    assert_eq!(offered(&r, "set service sa"), ["sample"]);
}

/// Another image or package may lack a feature that `config.boot` needs.
#[test]
fn without_the_feature_its_settings_are_not_dropped() {
    let Some(mut r) = rig() else { return };
    let saved = format!("{BOOT}sample {{\n    name a {{\n        interface eth0\n    }}\n}}\n");
    fs::write(r.env.paths.boot_file(), &saved).unwrap();
    let before = r.file("network");
    let error = r.system().boot().unwrap_err();
    assert!(
        error.contains("config.boot") && error.contains("sample"),
        "{error}"
    );
    assert_eq!(r.file("network"), before);
    let boot = r.env.paths.boot_file();
    assert_eq!(fs::read_to_string(&boot).unwrap(), saved);
    assert!(r.run("configure").1.contains("[sample] is not valid"));
    r.err("save");

    // the version before works, and this one stays beside it
    fs::write(file::beside(&boot, ".prev"), BOOT).unwrap();
    r.reboot();
    r.ok("save");
    assert_eq!(fs::read_to_string(&boot).unwrap(), BOOT);
    let kept = fs::read_to_string(file::beside(&boot, ".unreadable")).unwrap();
    assert_eq!(kept, saved);
}
