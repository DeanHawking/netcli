//! What `ubus call system` tells about the router. `None` if the text is not as
//! expected: it is then shown as it is.
use crate::show::columns::uptime;
use crate::system::json::{parse, Value};

/// A size in MiB.
fn mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
}

/// `show version`, from `ubus call system board`.
pub fn version(board: &str) -> Option<String> {
    let b = parse(board)?;
    let release = b.get("release")?;
    let r = |key: &str| release.get(key).and_then(Value::as_str).unwrap_or("-");
    let s = |key: &str| b.get(key).and_then(Value::as_str).unwrap_or("-");
    Some(format!(
        "Version:          {}\n\
         NetCLI:           {}\n\
         Kernel:           {}\n\
         Architecture:     {}\n\
         Hardware model:   {}\n",
        r("description"),
        env!("CARGO_PKG_VERSION"),
        s("kernel"),
        r("target"),
        s("model"),
    ))
}

/// `ubus call system board` (+ optional `ubus call system info`) -> key/value
/// lines. A missing or unparsable `info` only drops the lines it would give.
pub fn system(board: &str, info: Option<&str>) -> Option<String> {
    let b = parse(board)?;
    if !matches!(b, Value::Obj(_)) {
        return None;
    }
    let s = |key: &str| b.get(key).and_then(Value::as_str).map(String::from);
    let mut lines: Vec<(&str, String)> = Vec::new();
    for (label, key) in [
        ("Hostname", "hostname"),
        ("Model", "model"),
        ("Board", "board_name"),
        ("CPU", "system"),
    ] {
        lines.extend(s(key).map(|v| (label, v)));
    }
    if let Some(rel) = b.get("release") {
        let r = |key: &str| rel.get(key).and_then(Value::as_str);
        let text = match (r("description"), r("distribution"), r("version")) {
            (Some(d), _, _) => Some(d.to_string()),
            (None, Some(d), Some(v)) => Some(format!("{d} {v}")),
            _ => None,
        };
        if let Some(mut t) = text {
            if let Some(target) = r("target") {
                t.push_str(&format!(" ({target})"));
            }
            lines.push(("Release", t));
        }
    }
    for (label, key) in [("Kernel", "kernel"), ("Rootfs", "rootfs_type")] {
        lines.extend(s(key).map(|v| (label, v)));
    }
    if let Some(i) = info.and_then(parse) {
        if let Some(u) = i.get("uptime").and_then(Value::as_u64) {
            lines.push(("Uptime", uptime(u)));
        }
        if let Some(l) = i.get("load").and_then(Value::as_arr) {
            let vals: Vec<String> = l
                .iter()
                .filter_map(Value::as_f64)
                .map(|n| format!("{:.2}", n / 65536.0))
                .collect();
            if vals.len() == 3 {
                lines.push(("Load average", vals.join(" ")));
            }
        }
        if let Some(m) = i.get("memory") {
            let get = |k: &str| m.get(k).and_then(Value::as_u64);
            if let (Some(total), Some(free)) = (get("total"), get("free")) {
                let mut t = format!("{} total, {} free", mib(total), mib(free));
                if let Some(av) = get("available") {
                    t.push_str(&format!(", {} available", mib(av)));
                }
                lines.push(("Memory", t));
            }
        }
    }
    if lines.is_empty() {
        return None;
    }
    let w = lines.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
    let mut out = String::new();
    for (k, v) in lines {
        out.push_str(&format!("{k:<w$}  {v}\n"));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOARD: &str = r#"{
        "kernel": "6.12.67", "hostname": "OpenWrt", "system": "Intel(R) Xeon(R)",
        "model": "QEMU Standard PC (i440FX + PIIX, 1996)",
        "board_name": "qemu-standard-pc-i440fx-piix-1996", "rootfs_type": "ext4",
        "release": { "distribution": "OpenWrt", "version": "25.12.5",
                     "revision": "r12345", "target": "x86/64",
                     "description": "OpenWrt 25.12.5 r12345" }
    }"#;
    const INFO: &str = r#"{
        "uptime": 90061, "localtime": 1700000000,
        "load": [65536, 32768, 0],
        "memory": { "total": 262144000, "free": 209715200, "available": 230000000 }
    }"#;

    #[test]
    fn system_page() {
        let t = system(BOARD, Some(INFO)).unwrap();
        assert_eq!(
            t,
            "\
Hostname      OpenWrt
Model         QEMU Standard PC (i440FX + PIIX, 1996)
Board         qemu-standard-pc-i440fx-piix-1996
CPU           Intel(R) Xeon(R)
Release       OpenWrt 25.12.5 r12345 (x86/64)
Kernel        6.12.67
Rootfs        ext4
Uptime        1d 01:01:01
Load average  1.00 0.50 0.00
Memory        250.0 MiB total, 200.0 MiB free, 219.3 MiB available
"
        );
    }

    #[test]
    fn system_without_info_still_shows_the_board() {
        let t = system(BOARD, None).unwrap();
        assert!(t.contains("Hostname  OpenWrt"));
        assert!(!t.contains("Uptime"));
        let t = system(BOARD, Some("garbage")).unwrap();
        assert!(!t.contains("Uptime"));
    }

    #[test]
    fn system_builds_the_release_from_parts_when_there_is_no_description() {
        let b = r#"{"hostname":"r","release":{"distribution":"OpenWrt","version":"25.12.5"}}"#;
        assert!(system(b, None)
            .unwrap()
            .contains("Release   OpenWrt 25.12.5\n"));
    }

    #[test]
    fn system_gives_up_on_unexpected_shapes() {
        for bad in ["", "[]", "{}", "{\"unrelated\": 1}"] {
            assert_eq!(system(bad, None), None, "{bad:?}");
        }
    }
}
