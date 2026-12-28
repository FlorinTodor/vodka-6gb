// VODKA Continued, 2026-12-28. Show the active prompt override in Native F10.
// VODKA Continued, 2026-12-27. Port Catts1's optional keyboard walk via CAT (e5f57700).
// VODKA Continued, 2026-12-27. Port dsh38 and skuzadev's optional pilot controls (9aee8837, ec6b44f7).
// VODKA Continued, 2026-12-27. Adapt ash's keyboard gas ramp via skuzadev (bcf39640).
// VODKA Continued, 2026-12-27. Route overlay and first-person keys from native settings.
//! Keys and mouse on the menu: what `bindings.ini` says, each as an [`Item`], and what a change does to it (the input's own functions write the file
//! and go by it from the next frame on).
use hustler_input::AutoCenterMode;
use hustler_input::mnk::{self, PromptMode, SprintMode};

use super::menu::{Is, Item, Leaf};

/// Radians for one step of the mouse, and how fast the mouse moves the stick it stands for.
const AIM: [f32; 13] = [0.0004, 0.0006, 0.0008, 0.0010, 0.0012, 0.0015, 0.0018, 0.0022, 0.0026, 0.0030, 0.0040, 0.0050, 0.0060];
const STICK: [f32; 8] = [0.045, 0.075, 0.100, 0.135, 0.175, 0.220, 0.280, 0.350];
const GAS_RAMP_STEPS: [u16; 6] = [0, 300, 500, 700, 1000, 1500];
const CENTRE: [AutoCenterMode; 3] = [AutoCenterMode::Off, AutoCenterMode::Auto, AutoCenterMode::On];
const RESET: &str = "ResetDefaults";

/// What one of them is, and how it changes; `to`: which of its values.
struct Control {
    key: &'static str,
    label: &'static str,
    about: &'static str,
    now: fn() -> (Vec<String>, usize),
    set: fn(to: usize) -> Result<(), String>,
}

fn switch(on: bool) -> (Vec<String>, usize) {
    (vec!["off".into(), "on".into()], usize::from(on))
}

/// The one of them that is nearest to what is set.
fn nearest(of: &[f32], now: f32) -> usize {
    let far = |i: &usize| (of[*i] - now).abs();
    (0..of.len()).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0)
}

// Keep fractions from a hand-edited file visible until the player
// chooses another step. Index zero always represents 10 percent.
fn walk_choices(scale: f32) -> (Vec<String>, usize) {
    let percent = (scale * 100.0).round() as usize;
    let mut labels: Vec<_> = (10..=100).map(|v| format!("{v}%")).collect();
    if scale != percent as f32 / 100.0 {
        let at = labels.len();
        labels.push(format!("{scale} (custom)"));
        return (labels, at);
    }
    (labels, percent - 10)
}

// A short nonzero ramp must never display as off. Prefer the lower step on ties.
fn gas_ramp_index(saved: u16) -> usize {
    (usize::from(saved != 0)..GAS_RAMP_STEPS.len()).min_by_key(|&i| GAS_RAMP_STEPS[i].abs_diff(saved)).unwrap_or(0)
}

fn done<T>(written: Result<T, String>) -> Result<(), String> {
    written.map(|_| ())
}

const CONTROLS: [Control; 14] = [
    Control {
        key: "AimSensitivity",
        label: "Mouse speed",
        about: "How far the camera turns with the mouse. The keys [ and ] change it while you play.",
        now: || (AIM.map(|v| format!("{v:.4}")).to_vec(), nearest(&AIM, mnk::aim_sensitivity())),
        set: |to| done(mnk::set_aim_sensitivity(AIM[to])),
    },
    Control {
        key: "StickSensitivity",
        label: "Mouse speed as a stick",
        about: "Where the mouse stands for the right stick: on the weapon wheel, and while the key for that is held.",
        now: || (STICK.map(|v| format!("{v:.3}")).to_vec(), nearest(&STICK, mnk::stick_sensitivity())),
        set: |to| done(mnk::set_stick_sensitivity(STICK[to])),
    },
    Control {
        key: "InvertY",
        label: "Up and down swapped",
        about: "The camera looks down when the mouse goes up.",
        now: || switch(mnk::invert_y()),
        set: |to| done(mnk::set_invert_y(to == 1)),
    },
    Control {
        key: "WalkScale",
        label: "Walk speed",
        about: "How far the movement keys push the stick while holding Walk on foot. Bind Walk below to use it. Default 30%.",
        now: || walk_choices(mnk::walk_scale()),
        set: |to| {
            // Returning to the custom entry before the menu applies a change keeps the original fraction.
            if to == 91 { return Ok(()); }
            done(mnk::set_walk_scale(10 + to as u8))
        },
    },
    Control {
        key: "SprintMode",
        label: "Sprint key",
        about: "What the sprint key does for you: tap A again and again, hold A, click the left stick, or hold it.",
        now: || {
            let at = SprintMode::ALL.iter().position(|&m| m == mnk::sprint_mode()).unwrap_or(0);
            (SprintMode::ALL.map(|m| m.as_str().to_owned()).to_vec(), at)
        },
        set: |to| done(mnk::set_sprint_mode(SprintMode::ALL[to])),
    },
    Control {
        key: "KeyboardDriving",
        label: "Driving with the keyboard",
        about: "W and S for gas and brake, Shift and Ctrl to lean, Space for the handbrake. F5 changes it while you play.",
        now: || switch(mnk::keyboard_driving_setting()),
        set: |to| done(mnk::set_keyboard_driving(to == 1)),
    },
    Control {
        key: "VehicleAutoCenter",
        label: "Camera behind the car",
        about: "Whether it goes back there by itself: never, a moment after the mouse was moved, or as on the console. F8 goes through them.",
        now: || {
            let at = CENTRE.iter().position(|&m| m == mnk::vehicle_auto_center_mode()).unwrap_or(1);
            (vec!["never".into(), "after 1.5 s".into(), "always".into()], at)
        },
        set: |to| done(mnk::set_vehicle_auto_center_mode(CENTRE[to])),
    },
    Control {
        key: "GasRiseMs",
        label: "Gas ramp",
        about: "How long keyboard gas takes to reach full throttle in cars and boats. Off gives full gas at once.",
        now: || {
            let names = ["Off", "300 ms", "500 ms", "700 ms (recommended)", "1000 ms", "1500 ms"];
            (names.map(str::to_owned).to_vec(), gas_ramp_index(mnk::gas_rise_ms()))
        },
        set: |to| done(mnk::set_gas_rise_ms(GAS_RAMP_STEPS[to])),
    },
    Control {
        key: "NativeActions",
        label: "Actions of their own keys",
        about: "Keys for what no pad has a button for: headlights, a quick throw, the other shoulder, a dive, aiming from a car.",
        now: || switch(mnk::native_actions_enabled()),
        set: |to| done(mnk::set_native_actions_enabled(to == 1)),
    },
    Control {
        key: "AircraftBumperYaw",
        label: "Aircraft bumper yaw",
        about: "Enable separate roll and fire keys. With native actions and both yaw directions available, LB/RB or L1/R1 turn, X or Square holds the wheel and A or Cross also fires when supported.",
        now: || switch(mnk::aircraft_bumper_yaw_enabled()),
        set: |to| done(mnk::set_aircraft_bumper_yaw_enabled(to == 1)),
    },
    Control {
        key: "AircraftTenkeyless",
        label: "Aircraft tenkeyless",
        about: "With Aircraft bumper yaw on, use the four keyboard look directions for pitch and roll. Defaults to I/K and J/L. Conflicts keep the regular flight keys.",
        now: || switch(mnk::aircraft_tenkeyless_enabled()),
        set: |to| done(mnk::set_aircraft_tenkeyless_enabled(to == 1)),
    },
    Control {
        key: "WheelWeaponSwitch",
        label: "Weapons by the mouse wheel",
        about: "The wheel goes through the weapons on foot, and through what is on the weapon wheel.",
        now: || switch(mnk::wheel_weapon_switch_enabled()),
        set: |to| done(mnk::set_wheel_weapon_switch_enabled(to == 1)),
    },
    Control {
        key: "AutoPadLayout",
        label: "Follow the game's pad layout",
        about: "Keys do what they are called whatever layout the game has for pads. Off: each sends the button it is set to.",
        now: || switch(mnk::auto_pad_layout_enabled()),
        set: |to| done(mnk::set_auto_pad_layout(to == 1)),
    },
    Control {
        key: "Prompts",
        label: "Pictures of buttons",
        about: "What the game shows for a button: by itself what you use, keys, or those of an Xbox or a PlayStation pad.",
        now: || {
            let at = PromptMode::ALL.iter().position(|&m| m == mnk::prompt_mode()).unwrap_or(0);
            (PromptMode::ALL.map(|m| m.as_str().to_owned()).to_vec(), at)
        },
        set: |to| done(mnk::set_prompt_mode(PromptMode::ALL[to])),
    },
];

/// All of it as it is now. Nothing, if there is no keyboard and mouse for this player.
pub(super) fn leaf() -> Leaf {
    let mut items = Vec::new();
    if mnk::enabled() {
        items.extend(CONTROLS.iter().map(|c| {
            if c.key == "Prompts" && let Some(mode) = PromptMode::from_env() {
                let is = Is::Fixed { value: mode.as_str().into(), by: "LARP_PROMPTS" };
                return Item { key: c.key, label: c.label, about: c.about.into(), when: None, is };
            }
            let (of, at) = (c.now)();
            let when = (c.key == "Prompts").then_some("From the next start on.");
            let about = match (c.key, mnk::panel_key()) {
                ("KeyboardDriving", 0x74) | ("VehicleAutoCenter", 0x77) => {
                    format!("{} The overlay currently takes this key.", c.about)
                }
                _ => c.about.into(),
            };
            Item { key: c.key, label: c.label, about, when, is: Is::One { of, at } }
        }));
        items.extend(mnk::CONTROLS.iter().map(|m| {
            let about = format!("{} (Usually: {}.)", m.about, m.default_text);
            Item { key: m.key, label: m.label, about, when: None, is: Is::Key(mnk::format_binding(m.key)) }
        }));
        let about = "Every key and all of the above as they were in the beginning.".into();
        items.push(Item { key: RESET, label: "All as it was in the beginning", about, when: None, is: Is::Does });
    }
    Leaf { name: "Keys and mouse", items }
}

/// Whether `key` is one of these.
pub(super) fn has(key: &str) -> bool {
    CONTROLS.iter().any(|c| c.key == key)
}

pub(super) fn set(key: &str, to: usize) -> Result<(), String> {
    let control = CONTROLS.iter().find(|c| c.key == key).ok_or_else(|| format!("there is no `{key}`"))?;
    if to >= (control.now)().0.len() {
        return Err(format!("`{key}` has no value {to}"));
    }
    (control.set)(to)
}

pub(super) fn bind(key: &str, to: Option<u8>) -> Result<(), String> {
    done(mnk::set_binding(key, to))
}

pub(super) fn told(key: &str) -> Result<(), String> {
    if key == RESET { done(mnk::reset_defaults()) } else { Err(format!("there is no `{key}`")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_of_the_steps_is_what_is_set() {
        assert_eq!([0.0, 0.0022, 0.0023, 1.0].map(|v| nearest(&AIM, v)), [0, 7, 7, 12]);
        assert!(AIM.is_sorted() && STICK.is_sorted());
    }

    #[test]
    fn walk_speed_keeps_custom_fractions_and_the_whole_percent_range() {
        assert!(has("WalkScale") && !has("Walk"));
        assert!(mnk::CONTROLS.iter().any(|m| m.key == "Walk" && m.default_text == "none"));
        for percent in 10..=100 {
            let (labels, at) = walk_choices(percent as f32 / 100.0);
            assert_eq!(labels.len(), 91);
            assert_eq!(at + 10, percent);
            assert_eq!(labels[at], format!("{percent}%"));
        }
        let (labels, at) = walk_choices(0.375);
        assert_eq!(labels[at], "0.375 (custom)");
        assert_eq!((labels[27].as_str(), labels[28].as_str()), ("37%", "38%"));
    }

    #[test]
    fn keyboard_gas_choices_match_the_launcher() {
        assert_eq!(GAS_RAMP_STEPS.map(gas_ramp_index), [0, 1, 2, 3, 4, 5]);
        assert_eq!([1, 400, 401, 699, 5000].map(gas_ramp_index), [1, 1, 2, 3, 5]);
        assert!(has("GasRiseMs") && !has("GasFallMs"));
    }

    #[test]
    fn pilot_switches_and_keys_use_distinct_controls() {
        assert!(has("AircraftBumperYaw") && has("AircraftTenkeyless"));
        for key in ["AircraftRollLeft", "AircraftRollRight", "AircraftFire"] {
            assert!(!has(key) && mnk::CONTROLS.iter().any(|entry| entry.key == key));
        }
    }

    #[test]
    fn each_has_a_name_of_its_own() {
        let names: std::collections::HashSet<_> = CONTROLS.iter().map(|c| c.key).chain(mnk::CONTROLS.iter().map(|m| m.key)).chain([RESET]).collect();
        assert_eq!(names.len(), CONTROLS.len() + mnk::CONTROLS.len() + 1);
        assert!(has("InvertY") && !has("LT"));
        assert!(set("LT", 0).is_err() && set("InvertY", 2).is_err() && told("InvertY").is_err());
    }
}
