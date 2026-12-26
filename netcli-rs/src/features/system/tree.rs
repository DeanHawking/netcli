//! `system`: name, users, clock, log and kernel; `service`: NTP and SSH.
use super::sysctl;
use super::timezones::TIME_ZONES;
use crate::config::common::{service, system, PORT_NUMBER};
use crate::config::param::{Choices, ParamType};
use crate::config::schema::{flag, leaf, multi, node, tag, Schema};

pub const TREE: &[Schema] = &[
    service(&[
        node(
            "ntp",
            "Time from the network",
            &[
                leaf(
                    "interface",
                    "Also serve the time to the network of this interface",
                    ParamType::InterfaceName,
                ),
                tag("server", "NTP server", ParamType::Host, &[]),
            ],
        ),
        node(
            "ssh",
            "SSH server",
            &[
                leaf(
                    "client-keepalive-interval",
                    "How often to check that the client is still there",
                    ParamType::Number(1, 65_535, &[("<1-65535>", "Seconds")]),
                ),
                flag("disable-password-authentication", "Only accept public keys"),
                multi("port", "Port to listen on (default 22)", PORT_NUMBER),
            ],
        ),
    ]),
    system(&[
        leaf("host-name", "Name of the router", ParamType::Hostname),
        node(
            "login",
            "Who may log in",
            &[tag(
                "user",
                "User account",
                ParamType::OneOf(&[("root", "The only user of OpenWrt")]),
                &[node(
                    "authentication",
                    "How the user proves who they are",
                    &[
                        leaf(
                            "encrypted-password",
                            "Hash of the password",
                            ParamType::PasswordHash,
                        ),
                        leaf(
                            "plaintext-password",
                            "Password; 'commit' turns it into encrypted-password",
                            ParamType::Text,
                        ),
                        tag(
                            "public-keys",
                            "SSH key",
                            ParamType::KeyName,
                            &[
                                leaf(
                                    "key",
                                    "The long middle part of the .pub file",
                                    ParamType::Base64,
                                ),
                                leaf(
                                    "type",
                                    "The first word of the .pub file",
                                    ParamType::OneOf(KEY_TYPES),
                                ),
                            ],
                        ),
                    ],
                )],
            )],
        ),
        node(
            "sysctl",
            "Settings of the kernel",
            &[tag(
                "parameter",
                "Setting, named as 'sysctl' does",
                sysctl::NAME,
                &[leaf("value", "Its value", sysctl::VALUE)],
            )],
        ),
        node(
            "syslog",
            "System log",
            &[tag(
                "host",
                "Server to send the log to",
                ParamType::Host,
                &[
                    leaf("port", "Port of the server (default 514)", PORT_NUMBER),
                    leaf(
                        "protocol",
                        "Protocol (default udp)",
                        ParamType::OneOf(&[("tcp", "TCP"), ("udp", "UDP")]),
                    ),
                ],
            )],
        ),
        leaf(
            "time-zone",
            "Time zone of the clock (default UTC)",
            ParamType::OneOf(TIME_ZONES),
        ),
    ]),
];

/// What OpenWrt's dropbear is built with.
const KEY_TYPES: Choices = &[
    ("sk-ssh-ed25519@openssh.com", "Ed25519 on a security key"),
    ("ssh-ed25519", "Ed25519"),
    ("ssh-rsa", "RSA"),
];
