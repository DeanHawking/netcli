//! For our own image on an x86 computer or a virtual machine: two
//! images side by side, and the factory reset.
//!
//! - `images.rs`: adds, deletes, renames images
//! - `disk.rs`: the partitions, one per image
//! - `menu.rs`: the boot menu, which is also the list of the images
//! - `source.rs`: reads an image file
mod disk;
mod images;
mod menu;
mod source;
#[cfg(test)]
mod tests;

use crate::cli::command::{command, Call, Command, Token};
use crate::config::param::{CustomType, ParamType};
use crate::output::Done;
use crate::registry::Feature;
use crate::show::columns;
use crate::system::runner::Env;
use images::Images;
use menu::STOCK;
use source::Source;
use std::path::PathBuf;

pub const FEATURE: Feature = Feature {
    commands: COMMANDS,
    ..Feature::NONE
};

const IMAGE: Token = Token::Param {
    name: "image",
    ty: ParamType::Custom(&CustomType {
        is_valid: |s| ParamType::Path.matches(s),
        help: &[
            ("<file>", "OpenWrt image on this router"),
            ("<http(s)://...>", "OpenWrt image to download"),
        ],
        names: None,
    }),
};

const IMAGE_NAME: ParamType = ParamType::Custom(&CustomType {
    is_valid: |s| {
        let allowed = |c: char| c.is_ascii_alphanumeric() || ".+-_".contains(c);
        // the menu of a fresh image has this title
        s != STOCK && (1..=64).contains(&s.len()) && !s.starts_with('-') && s.chars().all(allowed)
    },
    help: &[("<name>", "Name of an image, see 'show system image'")],
    names: Some(|env, _| images::names(env)),
});

const NAME: Token = Token::Param {
    name: "name",
    ty: IMAGE_NAME,
};

const NEW_NAME: Token = Token::Param {
    name: "new",
    ty: IMAGE_NAME,
};

const COMMANDS: &[Command] = &[
    command!(["add" "system" "image" IMAGE], "Install a new image next to the running one", Run(add_image)),
    command!(["add" "system" "image" IMAGE "now"], "Without asking; copies the configuration, starts by default", Run(add_image)),
    command!(["delete" "system" "image" NAME], "Take an image off the disk", Run(delete_image)),
    command!(["delete" "system" "image" NAME "now"], "Without asking", Run(delete_image)),
    command!(["rename" "system" "image" NAME "to" NEW_NAME], "Rename an installed image", Run(rename_image)),
    command!(["reset" "system" "factory-default"], "Erase everything that was changed and restart", Run(factory_reset)),
    command!(["reset" "system" "factory-default" "now"], "Without asking", Run(factory_reset)),
    command!(["set" "system" "image" "default-boot" NAME], "Set the image that starts by default", Run(set_default_image)),
    command!(["show" "system" "image"], "Show the installed images", Run(show_images)),
];

/// Kernels and the boot menu.
fn boot(env: &Env) -> PathBuf {
    env.paths.root.join("boot")
}

fn show_images(c: &Call) -> Done {
    let images = Images::new(c.env)?;
    let yes = |b: bool| if b { "Yes" } else { "" }.to_string();
    let rows = images.list().into_iter();
    let rows: Vec<Vec<String>> = rows
        .map(|(name, default, running)| vec![name.into(), yes(default), yes(running)])
        .collect();
    Ok(columns::table(&["Name", "Default boot", "Running"], &rows))
}

fn add_image(c: &Call) -> Done {
    let mut images = Images::locked(c.env)?;
    // before anything is downloaded
    images.check_room()?;
    let source = Source::new(c.env, c.param("image"))?;
    images.check_size(&source)?;
    let (mut keep, mut default) = (true, true);
    if c.asks() {
        if let Some(old) = images.replaced() {
            let question = format!("The new image replaces \"{old}\". Continue?");
            if !c.env.confirm(&question, false)? {
                return Ok(String::new());
            }
        }
        let question = format!(
            "{}Copy the saved configuration and the SSH host keys \
             to the new image?",
            (c.unsaved)()
        );
        keep = c.env.confirm(&question, true)?;
        let question = "Start the new image by default?";
        default = c.env.confirm(question, true)?;
    }
    let name = images
        .add(&source, keep, default)
        .map_err(|e| format!("The image was not installed: {e}\nThe running one is unchanged"))?;
    Ok(match default {
        true => format!("The image \"{name}\" is installed; it starts at the next 'reboot'.\n"),
        false => format!(
            "The image \"{name}\" is installed. To start it, choose it in the boot \
             menu, or use 'set system image default-boot {name}'.\n"
        ),
    })
}

fn set_default_image(c: &Call) -> Done {
    let name = c.param("name");
    Images::locked(c.env)?.set_default(name)?;
    Ok(format!("The image \"{name}\" starts by default now\n"))
}

fn rename_image(c: &Call) -> Done {
    let (name, new) = (c.param("name"), c.param("new"));
    Images::locked(c.env)?.rename(name, new)?;
    Ok(format!("The image \"{name}\" was renamed to \"{new}\"\n"))
}

fn delete_image(c: &Call) -> Done {
    let name = c.param("name");
    let mut images = Images::locked(c.env)?;
    let question = format!("Delete the image {name} with its configuration?");
    if c.asks() && !c.env.confirm(&question, false)? {
        return Ok(String::new());
    }
    images.delete(name)?;
    Ok(format!("The image \"{name}\" is deleted\n"))
}

/// Erases everything that was changed since the image was installed.
fn factory_reset(c: &Call) -> Done {
    let question = "This erases the configuration, the passwords, the SSH keys and \
                    everything installed later, and restarts the router. Continue?";
    if c.asks() && !c.env.confirm(question, false)? {
        return Ok(String::new());
    }
    match c.env.runner.run_visible(&["firstboot", "-y", "-r"]) {
        true => Ok("The router restarts with the factory configuration\n".into()),
        false => Err("The system could not be reset".into()),
    }
}
