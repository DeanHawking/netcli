//! Shows what the programs of OpenWrt print: as it is, or as a table.
pub mod columns;

use crate::output::Done;
use crate::system::runner::Env;

/// The output of a program as it is.
pub fn plain(env: &Env, argv: &[&str]) -> Done {
    rendered(env, argv, |_| None)
}

/// The output of a program as a table.
pub fn table(env: &Env, argv: &[&str], render: impl Fn(&str) -> String) -> Done {
    rendered(env, argv, |text| Some(render(text)))
}

/// The answer to a ubus call as a table.
pub fn ubus(
    env: &Env,
    object: &str,
    method: &str,
    render: impl Fn(&str) -> Option<String>,
) -> Done {
    json(env, &["ubus", "call", object, method], render)
}

/// JSON of a program as a table.
pub fn json(env: &Env, argv: &[&str], render: impl Fn(&str) -> Option<String>) -> Done {
    rendered(env, argv, render)
}

/// What `render` makes of the output. The output itself is shown if it makes
/// nothing of it or the program failed. Complaints are always shown.
fn rendered(env: &Env, argv: &[&str], render: impl Fn(&str) -> Option<String>) -> Done {
    let r = env.runner.run(argv);
    let text = r.success.then(|| render(&r.stdout)).flatten();
    let text = text.unwrap_or(r.stdout) + &r.stderr;
    match r.success {
        true => Ok(text),
        false => Err(text),
    }
}
