//! Commands that need the services of a commit.
use super::Session;
use crate::config::tree::at;
use crate::output::Done;
use crate::system::runner::Env;

impl Session {
    /// `restart <service>`: `node` is its part of the tree, `script` its init
    /// script.
    pub(super) fn restart(&self, env: &Env, node: &str, script: &str) -> Done {
        if at(&self.known(env), node).is_none() {
            let name = node.trim_start_matches("service ");
            return Err(format!("'service {name}' is not in the configuration"));
        }
        let restarted = self.system(env).restart(script);
        restarted.map_err(|e| format!("The service could not be restarted\n{e}"))?;
        Ok(String::new())
    }

    /// A line for questions before a restart.
    pub(super) fn unsaved(&self, env: &Env) -> &'static str {
        match self.system(env).is_saved() {
            true => "",
            false => "The running configuration is not saved.\n",
        }
    }
}
