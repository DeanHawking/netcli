use crate::cli::command::{Action, Mode};
use crate::cli::parser::match_line;
use crate::features::REGISTRY;

/// The program that a line starts, or why it does not.
fn starts(line: &str, interactive: bool) -> Result<String, String> {
    let words: Vec<&str> = line.split(' ').collect();
    let found = match_line(&REGISTRY.commands, Mode::Operational, &words);
    let found = found.map_err(|e| e.to_string())?;
    match found.command.action {
        Action::Watch(program) => Ok(program(&found, interactive)?.join(" ")),
        _ => Err("another kind of command".into()),
    }
}

#[test]
fn the_programs_get_their_arguments() {
    for (line, program) in [
        ("ssh 10.0.0.1", "ssh 10.0.0.1"),
        ("ssh me@nas port 2222", "ssh -p 2222 me@nas"),
        ("scp /tmp/a me@nas:/b", "scp /tmp/a me@nas:/b"),
        ("scp nas:/b /tmp rec port 22", "scp -r -P 22 nas:/b /tmp"),
        ("wget http://nas/a", "wget http://nas/a"),
        (
            "wget https://nas/a to /tmp/b",
            "wget -O /tmp/b https://nas/a",
        ),
        ("nslookup nas 1.1.1.1", "nslookup nas 1.1.1.1"),
        ("ash", "ash -l"),
        ("top", "top"),
    ] {
        assert_eq!(starts(line, true).as_deref(), Ok(program), "{line}");
    }
}

/// None of them may pass for an option of the program.
#[test]
fn values_are_checked() {
    for line in [
        "ssh -oProxyCommand=x",
        "ssh -x@nas",
        "ssh me@-x",
        "scp -S /tmp/a",
        "wget -h",
        "wget file:///etc/shadow",
        "nslookup -debug",
    ] {
        assert!(starts(line, true).is_err(), "{line}");
    }
}

#[test]
fn a_script_does_not_wait_for_somebody() {
    assert!(starts("ash", false).is_err());
    assert_eq!(starts("top", false).as_deref(), Ok("top -b -n 1"));
}
