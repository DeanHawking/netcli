//! The commands of the core: the session, the configuration and its history.
//! Those about the router itself come from the features. Parser, help and
//! completion read the same declarations.
mod configuration;
mod operational;

pub use configuration::COMMANDS as CONFIGURATION;
pub use operational::COMMANDS as OPERATIONAL;

use crate::config::param::ParamType;

/// Which commit: see `show system commit`.
const REVISION: ParamType = ParamType::Number(
    0,
    20,
    &[("<0-20>", "Revision, see 'show system commit'; 0 is running")],
);
