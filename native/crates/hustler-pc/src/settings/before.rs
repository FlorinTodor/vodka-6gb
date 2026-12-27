//! Options of the layer that ran this game before that have no key here. Its players bring their `settings.ini` along,
//! and it writes every option it has into it. So a key of its is not a mistake of the player's: nothing is said of one at its default, one line
//! names all that are set and would do something, and of what is gone on purpose the log says nothing.
//!
//! Who makes one takes its key out of here.

/// There is nothing for them here yet.
pub(super) const LATER: &[&str] = &[
    "anti_lag",
    "color_filter",
    "controller_connection",
    "controller_cop_scanner",
    "controller_edge_left_fn",
    "controller_edge_left_paddle",
    "controller_edge_right_fn",
    "controller_edge_right_paddle",
    "controller_haptics_boost",
    "controller_light_bar",
    "controller_light_bar_color",
    "controller_light_bar_jason",
    "controller_light_bar_lucia",
    "controller_mute_button",
    "controller_remap_boat_circle",
    "controller_remap_boat_cross",
    "controller_remap_boat_down",
    "controller_remap_boat_l1",
    "controller_remap_boat_l2",
    "controller_remap_boat_l3",
    "controller_remap_boat_left",
    "controller_remap_boat_options",
    "controller_remap_boat_r1",
    "controller_remap_boat_r2",
    "controller_remap_boat_r3",
    "controller_remap_boat_right",
    "controller_remap_boat_square",
    "controller_remap_boat_touchpad_click",
    "controller_remap_boat_triangle",
    "controller_remap_boat_up",
    "controller_remap_circle",
    "controller_remap_cross",
    "controller_remap_down",
    "controller_remap_drive_circle",
    "controller_remap_drive_cross",
    "controller_remap_drive_down",
    "controller_remap_drive_l1",
    "controller_remap_drive_l2",
    "controller_remap_drive_l3",
    "controller_remap_drive_left",
    "controller_remap_drive_options",
    "controller_remap_drive_r1",
    "controller_remap_drive_r2",
    "controller_remap_drive_r3",
    "controller_remap_drive_right",
    "controller_remap_drive_square",
    "controller_remap_drive_touchpad_click",
    "controller_remap_drive_triangle",
    "controller_remap_drive_up",
    "controller_remap_drone_circle",
    "controller_remap_drone_cross",
    "controller_remap_drone_down",
    "controller_remap_drone_l1",
    "controller_remap_drone_l2",
    "controller_remap_drone_l3",
    "controller_remap_drone_left",
    "controller_remap_drone_options",
    "controller_remap_drone_r1",
    "controller_remap_drone_r2",
    "controller_remap_drone_r3",
    "controller_remap_drone_right",
    "controller_remap_drone_square",
    "controller_remap_drone_touchpad_click",
    "controller_remap_drone_triangle",
    "controller_remap_drone_up",
    "controller_remap_fly_circle",
    "controller_remap_fly_cross",
    "controller_remap_fly_down",
    "controller_remap_fly_l1",
    "controller_remap_fly_l2",
    "controller_remap_fly_l3",
    "controller_remap_fly_left",
    "controller_remap_fly_options",
    "controller_remap_fly_r1",
    "controller_remap_fly_r2",
    "controller_remap_fly_r3",
    "controller_remap_fly_right",
    "controller_remap_fly_square",
    "controller_remap_fly_touchpad_click",
    "controller_remap_fly_triangle",
    "controller_remap_fly_up",
    "controller_remap_l1",
    "controller_remap_l2",
    "controller_remap_l3",
    "controller_remap_left",
    "controller_remap_options",
    "controller_remap_r1",
    "controller_remap_r2",
    "controller_remap_r3",
    "controller_remap_right",
    "controller_remap_square",
    "controller_remap_touchpad_click",
    "controller_remap_triangle",
    "controller_remap_up",
    "controller_speaker",
    "controller_speaker_phone",
    "controller_speaker_volume",
    "controller_swipe_down",
    "controller_swipe_down_hold",
    "controller_swipe_left",
    "controller_swipe_left_hold",
    "controller_swipe_right",
    "controller_swipe_right_hold",
    "controller_swipe_up",
    "controller_swipe_up_hold",
    "controller_touchpad",
    "controller_touchpad_invert",
    "controller_touchpad_sensitivity",
    "controller_trigger_aim",
    "controller_trigger_brake",
    "controller_trigger_gas",
    "controller_trigger_shoot",
    "controller_trigger_stiffness",
    "controller_trigger_strength",
    "controller_vibration_strength",
    "controller_wanted_stars",
    "first_person_key",
    "frame_warp_reach",
    "hdr_black_level",
    "hdr_brightness",
    "hdr_paper_white",
    "hdr_peak_brightness",
    "left_stick_curve",
    "left_stick_sensitivity",
    "menu_key",
    "neural_rendering_auto_mask",
    "neural_rendering_detail",
    "neural_rendering_local_tone",
    "neural_rendering_passes",
    "neural_rendering_preset",
    "neural_rendering_skin_detail",
    "neural_rendering_strength",
    "neural_rendering_style",
    "overlay_opacity",
    "panel_key",
    "perf_alerts",
    "raw_reflections",
    "right_stick_curve",
    "right_stick_sensitivity",
    "shadow_smoothing",
    "texture_sharpness",
    "field_of_view",
    "f10_menu_style",
    "menu_opacity",
    "panel_opacity",
    "trainer_opacity",
    "trainer_scale",
    "language",
    "rr_preset",
    "exposure",
    "borderless",
    "live_drop_late",
    "live_tear_line",
    "dlss_mfg_unlock",
    "antilag2",
    "vram_limit",
    "hdr_tonemap",
    "hdr_peak_nits",
    "hdr_game_nits",
    "hdr_vignette",
    "hdr_black_floor",
    "hdr_exposure",
    "hdr_highlights",
    "hdr_shadows",
    "hdr_contrast",
    "hdr_saturation",
    "hdr_highlight_saturation",
    "hdr_blowout",
    "hdr_hue_correction",
    "hdr_grade_strength",
    "hdr_white_clip",
    "hdr_gamma_correction",
    "hdr_hue_processor",
    "hdr_per_channel",
    "hdr_blowout_restoration",
    "hdr_saturation_correction",
    "hdr_grade_hue_correction",
    "hdr_renodx_upgrade",
    "hdr_dither",
    "vehicle_camera",
    "texture_bias",
    "sun_shadow_sharpness",
    "dlss_nr_intensity",
    "dlss_nr_structure",
    "dlss_nr_tone",
    "dlss_nr_skin",
    "dlss_nr_model",
    "dlss_nr_automask",
];

/// Nothing is missing without them.
pub(super) const GONE: &[&str] = &[
    // (Says what `bindings.ini` decides, there and here.)
    "darner_mouse",
    // (What its menu did at once to many options, each of which stands in the file by itself.)
    "quality_preset",
    "rt_preset",
];

/// What the player should know of a key that is no option here.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Says {
    /// It is the earlier program's, and there is nothing to say.
    Nothing,
    /// It is set, and does nothing here yet.
    NotYet,
    /// Nobody knows it.
    Unknown,
}

pub(super) fn says(key: &str, value: &str) -> Says {
    if GONE.contains(&key) {
        Says::Nothing
    } else if !LATER.contains(&key) {
        Says::Unknown
    } else if value.eq_ignore_ascii_case("default") {
        Says::Nothing
    } else {
        Says::NotYet
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_game::settings::SETTINGS;

    #[test]
    fn a_key_is_an_option_here_or_the_earlier_programs() {
        for key in LATER.iter().chain(GONE) {
            assert!(!SETTINGS.iter().any(|s| s.key == *key), "{key} is an option by now");
            assert_eq!(LATER.iter().chain(GONE).filter(|k| *k == key).count(), 1, "{key} stands there twice");
        }
    }
}
