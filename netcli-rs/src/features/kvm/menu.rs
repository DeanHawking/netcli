//! The boot menu, `grub.cfg`.
use crate::system::disk::R;

/// The title of the only entry that OpenWrt writes.
pub const STOCK: &str = "OpenWrt";

const FAILSAFE: &str = "failsafe=true";

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub name: String,
    /// Number of the partition with the system.
    pub partition: u32,
    /// As GRUB sees it: `/boot/vmlinuz`.
    pub kernel: String,
    /// For the kernel, without `root=`.
    pub arguments: String,
}

#[derive(Debug, PartialEq)]
pub struct Menu {
    /// Console and timeout, as they were.
    head: Vec<String>,
    pub images: Vec<Image>,
    /// Which of the images starts by itself.
    pub default: usize,
}

impl Menu {
    pub fn parse(text: &str) -> R<Menu> {
        let mut head = Vec::new();
        let mut images: Vec<Image> = Vec::new();
        // the image of each entry
        let mut entries = Vec::new();
        let mut default = 0;
        let mut lines = text.lines();
        while let Some(line) = lines.next() {
            let words: Vec<&str> = line.split_whitespace().collect();
            if let Some(n) = line.trim().strip_prefix("set default=") {
                default = n.trim_matches('"').parse().unwrap_or(0);
            } else if words.first() == Some(&"menuentry") {
                let title = line.split('"').nth(1).unwrap_or_default();
                let body: Vec<&str> = lines
                    .by_ref()
                    .map(str::trim)
                    .take_while(|l| *l != "}")
                    .collect();
                let Some((image, failsafe)) = entry(title, &body) else {
                    return Err(format!("the entry '{title}' is not one of OpenWrt"));
                };
                if !failsafe {
                    images.push(image);
                }
                entries.push(images.len().saturating_sub(1));
            } else if entries.is_empty() {
                head.push(line.to_string());
            } else if !words.is_empty() {
                return Err(format!("'{line}' was not written by OpenWrt"));
            }
        }
        if images.is_empty() {
            return Err("there is no image".into());
        }
        Ok(Menu {
            head,
            default: entries.get(default).copied().unwrap_or(0),
            images,
        })
    }

    /// `disk` is the signature that the kernel finds the partitions by.
    pub fn to_text(&self, disk: &str) -> String {
        // two entries per image
        let mut text = format!("set default=\"{}\"\n", self.default * 2);
        for line in &self.head {
            text.push_str(line);
            text.push('\n');
        }
        for i in &self.images {
            let root = format!("root=PARTUUID={disk}-{:02x}", i.partition);
            for (title, failsafe) in [("", ""), (" (failsafe)", FAILSAFE)] {
                let words = [&i.kernel, failsafe, &root, &i.arguments];
                let words: Vec<&str> = words.into_iter().filter(|w| !w.is_empty()).collect();
                text.push_str(&format!(
                    "menuentry \"{}{title}\" {{\n\tlinux {}\n}}\n",
                    i.name,
                    words.join(" ")
                ));
            }
        }
        text
    }

    pub fn remove(&mut self, partition: u32) {
        let default = self.images.get(self.default).map(|i| i.partition);
        self.images.retain(|i| i.partition != partition);
        let same = |i: &Image| Some(i.partition) == default;
        self.default = self.images.iter().position(same).unwrap_or(0);
    }
}

/// An entry, and whether it is for the failsafe mode.
fn entry(title: &str, body: &[&str]) -> Option<(Image, bool)> {
    let [line] = body else { return None };
    let mut words = line.strip_prefix("linux ")?.split_whitespace();
    let kernel = words.next()?.to_string();
    let (mut partition, mut failsafe, mut arguments) = (None, false, Vec::new());
    for word in words {
        if let Some(root) = word.strip_prefix("root=PARTUUID=") {
            let (_, number) = root.rsplit_once('-')?;
            partition = u32::from_str_radix(number, 16).ok();
        } else if word == FAILSAFE {
            failsafe = true;
        } else {
            arguments.push(word);
        }
    }
    let image = Image {
        name: title.into(),
        partition: partition?,
        kernel,
        arguments: arguments.join(" "),
    };
    Some((image, failsafe))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// As the ImageBuilder writes it.
    pub const GRUB: &str = "serial --unit=0 --speed=115200 --word=8 --parity=no --stop=1 --rtscts=off
terminal_input console serial; terminal_output console serial

set default=\"0\"
set timeout=\"5\"
set root='(hd0,msdos1)'

menuentry \"OpenWrt\" {
\tlinux /boot/vmlinuz root=PARTUUID=96167327-02 rootwait  console=tty1 console=ttyS0,115200n8 noinitrd
}
menuentry \"OpenWrt (failsafe)\" {
\tlinux /boot/vmlinuz failsafe=true root=PARTUUID=96167327-02 rootwait  console=tty1 console=ttyS0,115200n8 noinitrd
}
";

    #[test]
    fn a_second_image_and_back() {
        let mut menu = Menu::parse(GRUB).unwrap();
        assert_eq!((menu.images.len(), menu.default), (1, 0));
        let first = menu.images[0].clone();
        assert_eq!((first.name.as_str(), first.partition), (STOCK, 2));
        menu.images.push(Image {
            name: "0.3".into(),
            partition: 3,
            kernel: "/boot/vmlinuz-3".into(),
            arguments: "rootwait quiet".into(),
        });
        menu.default = 1;
        let text = menu.to_text("0000abcd");
        assert!(
            text.starts_with("set default=\"2\"\nserial --unit=0"),
            "{text}"
        );
        assert!(text.contains("set timeout=\"5\"\n"), "{text}");
        assert!(text.contains(
            "menuentry \"0.3 (failsafe)\" {\n\tlinux /boot/vmlinuz-3 failsafe=true \
             root=PARTUUID=0000abcd-03 rootwait quiet\n}\n"
        ));
        assert_eq!(Menu::parse(&text).unwrap(), menu);
        // the default may be the failsafe entry of an image
        let failsafe = text.replace("default=\"2\"", "default=\"3\"");
        assert_eq!(Menu::parse(&failsafe).unwrap().default, 1);

        menu.remove(2);
        assert_eq!((menu.images.len(), menu.default), (1, 0));
    }

    #[test]
    fn foreign_menus_are_left_alone() {
        let windows = format!("{GRUB}menuentry \"Windows\" {{\n\tchainloader +1\n}}\n");
        for text in ["", &windows, &format!("{GRUB}source other.cfg\n")] {
            assert!(Menu::parse(text).is_err(), "{text}");
        }
    }
}
