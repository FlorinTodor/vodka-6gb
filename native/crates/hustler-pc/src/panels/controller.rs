// VODKA Continued, 2026-12-27. Match Normal's shared View binding and split click (8cb94504, 9cc2bd79).
// VODKA Continued, 2026-12-27. Port twinsticks' DualSense Edge controls via skuzadev (8cb94504).
// VODKA Continued, 2026-12-27. Port twinsticks' controller remaps via skuzadev (8cb94504).
// SPDX-License-Identifier: GPL-3.0-or-later
// https://git.vodka.build/skuza/vodka/pulls/19
// https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/8cb94504c5146be37b8916d68f2817874227627f
//! Normal's controller action rows. The menu keeps its original inputs.
use super::menu::{Is, Item, Leaf};
use crate::settings::controller;
use hustler_input::{mnk, remap};

struct Action {
    label: &'static str,
    seat: Option<usize>,
    button: usize,
    about: &'static str,
}

const ACTIONS: &[Action] = &[
    Action { label: "Foot / Sprint / Confirm", seat: Some(0), button: 0, about: "Sprint on foot, swim faster and confirm." },
    Action { label: "Foot / Jump / Climb", seat: Some(0), button: 2, about: "Jump and climb on foot." },
    Action { label: "Foot / Crouch", seat: Some(0), button: 8, about: "Crouch on foot." },
    Action { label: "Foot / Look behind", seat: Some(0), button: 9, about: "Look behind on foot." },
    Action { label: "Foot / Enter vehicle", seat: Some(0), button: 3, about: "Get into a vehicle." },
    Action { label: "Foot / Interact", seat: Some(0), button: 13, about: "Interact, and the partner menu." },
    Action { label: "Foot / D-pad left", seat: Some(0), button: 12, about: "The left contextual action on foot." },
    Action { label: "Foot / Fire", seat: Some(0), button: 7, about: "Fire or attack." },
    Action { label: "Foot / Aim", seat: Some(0), button: 6, about: "Aim." },
    Action { label: "Foot / Reload / Cancel", seat: Some(0), button: 1, about: "Reload, cancel and melee." },
    Action { label: "Foot / Weapon wheel", seat: Some(0), button: 4, about: "Hold it for the weapon wheel." },
    Action { label: "Foot / Take cover", seat: Some(0), button: 5, about: "Take cover." },
    Action { label: "Drive / Accelerate", seat: Some(1), button: 7, about: "Accelerate in a car or on a bike." },
    Action { label: "Drive / Brake", seat: Some(1), button: 6, about: "Brake in a car or on a bike." },
    Action { label: "Drive / Handbrake", seat: Some(1), button: 0, about: "The handbrake." },
    Action { label: "Drive / Horn", seat: Some(1), button: 8, about: "The horn." },
    Action { label: "Drive / Fire from vehicle", seat: Some(1), button: 5, about: "Fire from a car or a bike." },
    Action { label: "Drive / Weapon wheel", seat: Some(1), button: 4, about: "Hold it for the weapon wheel while driving." },
    Action { label: "Drive / Look behind", seat: Some(1), button: 9, about: "Look behind while driving." },
    Action { label: "Drive / Radio", seat: Some(1), button: 12, about: "The radio." },
    Action { label: "Drive / Headlights", seat: Some(1), button: 13, about: "The headlights." },
    Action { label: "Drive / Exit vehicle", seat: Some(1), button: 3, about: "Get out of a car or off a bike." },
    Action { label: "Fly / Throttle / Accelerate", seat: Some(3), button: 7, about: "Throttle in a plane, a helicopter or a blimp." },
    Action { label: "Fly / Yaw left", seat: Some(3), button: 2, about: "Turn the nose left." },
    Action { label: "Fly / Yaw right", seat: Some(3), button: 1, about: "Turn the nose right." },
    Action { label: "Fly / Fire", seat: Some(3), button: 5, about: "Fire the aircraft's weapons." },
    Action { label: "Fly / Landing gear", seat: Some(3), button: 8, about: "Raise and lower the landing gear." },
    Action { label: "Fly / Exit aircraft", seat: Some(3), button: 3, about: "Get out of the aircraft." },
    Action { label: "Drone / Drone up", seat: Some(4), button: 7, about: "Fly a drone up. Drones have their own buttons." },
    Action { label: "Drone / Drone down", seat: Some(4), button: 6, about: "Fly a drone down. Drones have their own buttons." },
    Action { label: "Boat / Accelerate", seat: Some(2), button: 7, about: "Accelerate a boat." },
    Action { label: "Boat / Brake", seat: Some(2), button: 6, about: "Brake a boat." },
    Action { label: "Boat / Boat jump", seat: Some(2), button: 2, about: "Jump with a boat." },
    Action { label: "Boat / Horn", seat: Some(2), button: 8, about: "The boat's horn." },
    Action { label: "Boat / Fire from boat", seat: Some(2), button: 5, about: "Fire from a boat." },
    Action { label: "Boat / Look behind", seat: Some(2), button: 9, about: "Look behind in a boat." },
    Action { label: "Boat / Exit boat", seat: Some(2), button: 3, about: "Get out of the boat." },
    Action { label: "Foot / Swim faster", seat: Some(0), button: 0, about: "Swim faster. The same button as Sprint / Confirm on foot." },
    Action { label: "All / Phone", seat: None, button: 10, about: "Open the phone. Up in menus. In every seat." },
    Action { label: "All / Quick navigation", seat: None, button: 11, about: "Hold it for quick navigation. In every seat." },
    Action { label: "All / Map", seat: None, button: 15, about: "Open the map. In every seat." },
    Action { label: "All / Pause menu", seat: None, button: 14, about: "Open the pause menu. In every seat." },
];

fn target(a: &Action, (yaw, fire): (bool, bool)) -> usize {
    match (a.seat, a.button) {
        (Some(3), 2) if yaw => 4,
        (Some(3), 1) if yaw => 5,
        (Some(3), 5) if fire => 0,
        (_, button) => button,
    }
}

fn display(layout: &remap::Layout, seat: Option<usize>, button: usize, split: bool) -> String {
    let sources = |set| remap::presses(layout, set).map(|to| to == button);
    let selected = sources(seat.unwrap_or_default());
    if seat.is_none() && (1..layout.len()).any(|s| sources(s) != selected) {
        return "Varies by seat".into();
    }
    let mut names = selected.iter().enumerate().filter(|&(_, &on)| on).map(|(i, _)| remap::name(i, split));
    let Some(first) = names.next() else { return "Unbound".into() };
    match names.count() {
        0 => first.into(),
        n => format!("{first} +{n}"),
    }
}

pub(super) fn leaf(split: bool) -> Leaf {
    let hint = remap::capture_help(split);
    let layout = controller::layout();
    let flight = mnk::aircraft_pad_layout();
    let mut items: Vec<_> = ACTIONS.iter().map(|a| {
        let button = target(a, flight);
        let value = display(&layout, a.seat, button, split);
        let unavailable = a.seat == Some(3) && a.button == 5 && flight == (true, false);
        Item {
            key: a.label,
            label: a.label,
            about: if unavailable { "Aircraft fire is unavailable with bumper yaw on this build. Turn bumper yaw off for the original controls.".into() } else { a.about.into() },
            when: Some("Gameplay only. The game's button icons stay the same."),
            is: if unavailable { Is::Unavailable("Unavailable") } else { Is::Pad { seat: a.seat, button, value, hint } },
        }
    }).collect();
    for (key, label, about) in [
        ("reset_pad", "Reset all buttons", "Restore action buttons in every seat. Keep separate Edge choices."),
        ("follow_pad", "Use desktop buttons", "Use desktop action buttons in every seat. Keep separate Edge choices."),
    ] {
        if key == "follow_pad" && !controller::has_desktop() {
            continue;
        }
        items.push(Item { key, label, about: about.into(), when: None, is: Is::Does });
    }
    Leaf { name: "Controller", items }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnect_refreshes_both_the_button_and_its_capture_hint() {
        let layout = [[0; 16]; 5];
        for split in [false, true, false] {
            assert_eq!(display(&layout, None, 14, split).contains("Right click"), split);
            assert_eq!(display(&layout, None, 15, split).contains("Left click"), split);
            assert_eq!(remap::capture_help(split).contains("Menu"), split);
        }
    }

    #[test]
    fn all_actions_have_distinct_keys_and_flight_follows_the_available_routes() {
        assert_eq!(ACTIONS.len(), 42);
        for (i, action) in ACTIONS.iter().enumerate() {
            assert!(!ACTIONS[..i].iter().any(|other| other.label == action.label));
            assert!(action.button < 16 && action.seat.is_none_or(|s| s < 5));
        }
        let flight = |modes| ACTIONS.iter().filter(|a| a.seat == Some(3)).map(|a| target(a, modes)).collect::<Vec<_>>();
        assert_eq!(flight((false, false)), [7, 2, 1, 5, 8, 3]);
        assert_eq!(flight((true, false)), [7, 4, 5, 5, 8, 3]);
        assert_eq!(flight((true, true)), [7, 4, 5, 0, 8, 3]);
        let mut layout = [[0; 16]; 5];
        layout[3][14] = 16;
        assert_eq!(display(&layout, None, 14, false), "Varies by seat");
        assert_eq!(display(&layout, Some(3), 14, false), "Unbound");
    }
}
