//! Valve's physical pads on Linux (Steam Deck Desktop Mode without Steam
//! Input), mapped from the kernel's `/sys/class/input` capability masks so
//! button indices stay accurate across SteamOS kernel revisions.

/// Valve's USB vendor id.
const VALVE: u16 = 0x28de;
/// Steam's virtual gamepad (mapped correctly by the bundled SDL database).
const STEAM_VIRTUAL: u16 = 0x11ff;

const BUTTONS: [(u16, &str); 15] = [
    (0x130, "a"),
    (0x131, "b"),
    (0x133, "x"),
    (0x134, "y"),
    (0x136, "leftshoulder"),
    (0x137, "rightshoulder"),
    (0x13a, "back"),
    (0x13b, "start"),
    (0x13c, "guide"),
    (0x13d, "leftstick"),
    (0x13e, "rightstick"),
    (0x220, "dpup"),
    (0x221, "dpdown"),
    (0x222, "dpleft"),
    (0x223, "dpright"),
];

const STICKS: [(u16, &str); 4] = [
    (0x00, "leftx"),
    (0x01, "lefty"),
    (0x03, "rightx"),
    (0x04, "righty"),
];

const TRIGGER_AXES: [[u16; 2]; 2] = [[0x02, 0x05], [0x15, 0x14]];
const TRIGGER_BUTTONS: [u16; 2] = [0x138, 0x139];

/// A Linux input device as described by `/sys/class/input/event*/device`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Device {
    pub name: String,
    pub ids: [u16; 4],
    pub keys: Vec<u16>,
    pub axes: Vec<u16>,
}

/// Parses a `/sys` hex capability mask into sorted event codes.
pub fn codes(mask: &str) -> Vec<u16> {
    let mut out = Vec::new();
    for (word, hex) in mask.split_whitespace().rev().enumerate() {
        let bits = u64::from_str_radix(hex, 16).unwrap_or(0);
        for bit in 0..64 {
            if bits & (1 << bit) != 0 {
                out.push((word * 64 + bit) as u16);
            }
        }
    }
    out
}

fn button_order(keys: &[u16]) -> Vec<u16> {
    let mut sorted = keys.to_vec();
    sorted.sort_unstable();
    let band = |from: u16, to: u16| {
        sorted
            .iter()
            .copied()
            .filter(move |code| (from..to).contains(code))
    };
    band(0x100, 0x110)
        .chain(band(0x120, u16::MAX))
        .chain(band(0, 0x100))
        .chain(band(0x110, 0x120))
        .collect()
}

fn guid([bus, vendor, product, version]: [u16; 4]) -> String {
    [bus, vendor, product, version]
        .iter()
        .map(|id| format!("{:02x}{:02x}0000", id & 0xff, id >> 8))
        .collect()
}

/// Builds an SDL mapping line for a physical Valve gamepad from its Linux
/// capability codes. Returns `None` for non-Valve devices and for Steam's
/// virtual gamepad.
pub fn mapping(device: &Device) -> Option<String> {
    if device.ids[1] != VALVE || device.ids[2] == STEAM_VIRTUAL || !device.keys.contains(&0x130) {
        return None;
    }
    let buttons = button_order(&device.keys);
    let mut axes = device.axes.clone();
    axes.sort_unstable();
    let button = |code: u16| buttons.iter().position(|b| *b == code);
    let axis = |code: u16| axes.iter().position(|a| *a == code);
    let mut parts = vec![guid(device.ids), device.name.replace(',', " ")];
    for (code, name) in BUTTONS {
        if let Some(at) = button(code) {
            parts.push(format!("{name}:b{at}"));
        }
    }
    for (code, name) in STICKS {
        if let Some(at) = axis(code) {
            parts.push(format!("{name}:a{at}"));
        }
    }
    let triggers = TRIGGER_AXES
        .iter()
        .find_map(|[left, right]| {
            Some(format!(
                "lefttrigger:a{},righttrigger:a{}",
                axis(*left)?,
                axis(*right)?
            ))
        })
        .or_else(|| {
            let [left, right] = TRIGGER_BUTTONS;
            Some(format!(
                "lefttrigger:b{},righttrigger:b{}",
                button(left)?,
                button(right)?
            ))
        });
    parts.extend(triggers);
    parts.push("platform:Linux".into());
    Some(parts.join(",") + ",")
}

/// Reads `/sys/class/input` for physical Valve gamepads and returns their
/// SDL mapping lines separated by newlines.
#[cfg(target_os = "linux")]
pub fn valve_mappings() -> Option<String> {
    let read = |path: std::path::PathBuf| std::fs::read_to_string(path).ok();
    let hex = |text: Option<String>| text.and_then(|t| u16::from_str_radix(t.trim(), 16).ok());
    let lines: Vec<String> = std::fs::read_dir("/sys/class/input")
        .ok()?
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("event"))
        .filter_map(|entry| {
            let device = entry.path().join("device");
            let id = |name: &str| hex(read(device.join("id").join(name)));
            let found = Device {
                name: read(device.join("name"))?.trim().to_string(),
                ids: [
                    id("bustype")?,
                    id("vendor")?,
                    id("product")?,
                    id("version")?,
                ],
                keys: codes(&read(device.join("capabilities/key"))?),
                axes: codes(&read(device.join("capabilities/abs"))?),
            };
            mapping(&found)
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_steam_deck_across_kernel_revisions() {
        let keys = [
            0x130, 0x131, 0x133, 0x134, 0x136, 0x137, 0x138, 0x139, 0x13a, 0x13b, 0x13c, 0x13d,
            0x13e, 0x220, 0x221, 0x222, 0x223,
        ];
        let axes = vec![0x00, 0x01, 0x03, 0x04, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15];
        let older = Device {
            name: "Steam Deck".into(),
            ids: [0x0003, VALVE, 0x1205, 0x0111],
            keys: keys.to_vec(),
            axes: axes.clone(),
        };
        let mapped = mapping(&older).unwrap();
        assert!(mapped.starts_with(
            "03000000de2800000512000011010000,Steam Deck,a:b0,b:b1,x:b2,y:b3,leftshoulder:b4"
        ));
        assert!(mapped.contains("leftx:a0,lefty:a1,rightx:a2,righty:a3"));
        assert!(mapped.contains("lefttrigger:a9,righttrigger:a8"));

        // Newer kernel adds extra buttons before BTN_SOUTH; indices shift cleanly.
        let mut newer = older.clone();
        newer.keys.extend([0x121, 0x122, 0x126]);
        assert!(mapping(&newer).unwrap().contains(",a:b3,b:b4,x:b5,y:b6,"));

        // Steam Virtual Gamepad and Xbox controllers are untouched.
        let mut steam_virtual = older.clone();
        steam_virtual.ids[2] = STEAM_VIRTUAL;
        assert!(mapping(&steam_virtual).is_none());
        let mut xbox = older;
        xbox.ids[1] = 0x045e;
        assert!(mapping(&xbox).is_none());
    }
}
