//! How big real things are, so an AI doesn't have to guess. Everything is in meters.
use serde_json::{json, Value};

/// Name, other words for it, length (front to back), width, height, and its parts.
type Thing = (&'static str, &'static str, [f32; 3], &'static [(&'static str, f32)], &'static str);
const THINGS: &[Thing] = &[
    ("suv", "jeep 4x4 offroader crossover range rover land cruiser", [4.92, 2.0, 1.75], &[("wheelbase", 2.975), ("track_width", 1.685), ("tire_diameter", 0.757), ("tire_width", 0.275), ("rim_diameter", 0.535), ("ground_clearance", 0.214), ("front_overhang", 0.874), ("rear_overhang", 1.071), ("bumper_lower_edge_z", 0.28), ("hood_front_edge_z", 0.95), ("hood_rear_edge_z", 1.10), ("beltline_front_z", 1.13), ("beltline_rear_z", 1.20), ("roof_z", 1.715), ("windshield_base_from_front", 1.28), ("side_window_front_corner_from_front", 1.62), ("windshield_top_from_front", 2.04), ("roof_highest_from_front", 2.55), ("rear_glass_top_from_front", 4.42), ("rear_glass_base_from_front", 4.72), ("roof_width", 1.32), ("wheel_arch_radius", 0.43), ("front_door_from_front", 1.56), ("rear_door_from_front", 2.62), ("rear_door_end_from_front", 3.52), ("door_handle_z", 0.98), ("grille_width", 0.95), ("grille_height", 0.30), ("headlight_width", 0.48), ("headlight_height", 0.13), ("headlight_z", 0.80), ("tail_light_z", 0.95), ("mirror_width", 0.22), ("mirror_z", 1.17)], "Three tire diameters fit between the two wheels (3.9 of them make the wheelbase) and a little over one sits ahead of the front wheel's middle. The windshield begins 0.4 behind the front wheel's middle, so the hood is only a quarter of the length. The windows take a third of the height. Tires fill the arches with 5 cm of gap."),
    ("car", "sedan saloon limousine", [4.75, 1.84, 1.45], &[("wheelbase", 2.80), ("track_width", 1.58), ("tire_diameter", 0.66), ("tire_width", 0.225), ("rim_diameter", 0.46), ("ground_clearance", 0.14), ("front_overhang", 0.88), ("rear_overhang", 1.07), ("hood_front_edge_z", 0.72), ("hood_rear_edge_z", 0.96), ("beltline_z", 0.98), ("trunk_z", 1.08), ("windshield_base_from_front", 1.45), ("windshield_top_from_front", 2.20), ("roof_rear_from_front", 3.30), ("rear_glass_base_from_front", 4.05), ("roof_width", 1.15), ("wheel_arch_radius", 0.37)], "Three boxes: hood, cabin, trunk. The windows take about a third of the height. The windshield lies at about 30 degrees."),
    ("sports car", "supercar coupe race racing", [4.55, 1.95, 1.22], &[("wheelbase", 2.65), ("track_width", 1.65), ("tire_diameter", 0.70), ("front_tire_width", 0.245), ("rear_tire_width", 0.325), ("rim_diameter", 0.51), ("ground_clearance", 0.11), ("front_overhang", 1.0), ("rear_overhang", 0.90), ("hood_front_edge_z", 0.55), ("fender_top_z", 0.80), ("beltline_z", 0.86), ("windshield_base_from_front", 1.35), ("roof_top_from_front", 2.25), ("wheel_arch_radius", 0.38)], "Low and wide, height about 62% of the width. The fenders stand above the hood and the rear is wider than the cabin."),
    ("pickup", "truck ute", [5.85, 2.03, 1.95], &[("wheelbase", 3.68), ("track_width", 1.73), ("tire_diameter", 0.82), ("tire_width", 0.275), ("ground_clearance", 0.24), ("front_overhang", 0.95), ("rear_overhang", 1.22), ("windshield_base_from_front", 1.56), ("windshield_top_from_front", 2.36), ("front_door_from_front", 1.72), ("cab_rear_from_front", 4.00), ("hood_z", 1.25), ("beltline_z", 1.30), ("bed_length", 1.70), ("bed_width", 1.45), ("bed_depth", 0.54), ("cab_length", 2.35), ("wheel_arch_radius", 0.49)], "The hood is nearly flat and high, the bed rails line up with the beltline."),
    ("van", "minibus delivery", [5.9, 2.05, 2.6], &[("wheelbase", 3.6), ("tire_diameter", 0.70), ("ground_clearance", 0.18), ("hood_z", 1.15), ("beltline_z", 1.25), ("windshield_base_from_front", 0.75)], "A short sloping nose and one tall box."),
    ("bus", "coach", [12.0, 2.55, 3.1], &[("wheelbase", 5.9), ("tire_diameter", 0.97), ("floor_z", 0.35), ("window_bottom_z", 1.05), ("window_top_z", 2.35), ("door_width", 1.2), ("front_overhang", 2.7)], ""),
    ("semi truck", "lorry trailer", [16.5, 2.55, 4.0], &[("cab_length", 2.3), ("trailer_length", 13.6), ("tire_diameter", 1.02), ("trailer_floor_z", 1.2)], ""),
    ("motorcycle", "motorbike", [2.10, 0.80, 1.15], &[("wheelbase", 1.43), ("front_tire_diameter", 0.60), ("rear_tire_diameter", 0.63), ("rear_tire_width", 0.18), ("seat_z", 0.81), ("handlebar_z", 1.02), ("fork_angle_degrees", 25.0)], ""),
    ("bicycle", "bike cycle", [1.75, 0.60, 1.05], &[("wheelbase", 1.02), ("wheel_diameter", 0.69), ("tire_width", 0.035), ("saddle_z", 0.95), ("crank_z", 0.27), ("tube_diameter", 0.035)], ""),
    ("person", "human man woman adult character body figure", [0.28, 0.46, 1.75], &[("head_height", 0.225), ("head_width", 0.155), ("head_depth", 0.195), ("eyes_z", 1.64), ("chin_z", 1.525), ("shoulder_z", 1.44), ("shoulder_width", 0.42), ("chest_depth", 0.24), ("waist_z", 1.07), ("waist_width", 0.29), ("hip_z", 0.92), ("hip_width", 0.34), ("knee_z", 0.50), ("ankle_z", 0.08), ("upper_arm_length", 0.31), ("forearm_length", 0.26), ("hand_length", 0.19), ("fingertips_z", 0.66), ("foot_length", 0.265), ("neck_width", 0.115), ("thigh_width", 0.165), ("calf_width", 0.115)], "7.5 heads tall. Elbows are level with the waist, wrists with the crotch at half the height. Eyes sit halfway up the head."),
    ("child", "kid boy girl", [0.20, 0.31, 1.20], &[("head_height", 0.20), ("head_width", 0.145), ("shoulder_z", 0.94), ("shoulder_width", 0.28), ("hip_z", 0.58), ("knee_z", 0.32), ("foot_length", 0.19)], "6 heads tall."),
    ("dog", "labrador retriever wolf hound puppy", [1.05, 0.26, 0.78], &[("shoulder_z", 0.57), ("back_z", 0.55), ("chest_depth", 0.27), ("chest_width", 0.20), ("belly_z", 0.33), ("body_length", 0.62), ("head_length", 0.24), ("muzzle_length", 0.10), ("neck_length", 0.18), ("elbow_z", 0.30), ("leg_width", 0.055), ("tail_length", 0.35)], "The body is a little longer than it is tall. Legs are half the height. Hind legs bend back at the hock, 0.16 above the floor."),
    ("cat", "kitten", [0.48, 0.13, 0.35], &[("shoulder_z", 0.25), ("chest_depth", 0.11), ("head_width", 0.09), ("head_length", 0.10), ("tail_length", 0.28), ("ear_height", 0.05)], ""),
    ("horse", "pony stallion mare", [2.40, 0.55, 2.10], &[("withers_z", 1.60), ("back_z", 1.50), ("chest_depth", 0.72), ("belly_z", 0.86), ("body_length", 1.60), ("head_length", 0.62), ("neck_length", 0.85), ("knee_z", 0.48), ("hock_z", 0.60), ("hoof_width", 0.13), ("leg_width", 0.09)], "The body fits a square: as long as the withers are high. The head is as long as the neck is deep at its base, and 2.5 heads make the body."),
    ("elephant", "", [6.0, 2.0, 3.2], &[("shoulder_z", 3.2), ("belly_z", 1.35), ("trunk_length", 1.9), ("ear_height", 1.4), ("leg_width", 0.45), ("head_height", 1.1), ("tusk_length", 1.2)], ""),
    ("lion", "tiger panther big cat", [1.9, 0.45, 1.15], &[("shoulder_z", 1.05), ("chest_depth", 0.48), ("head_length", 0.38), ("head_width", 0.28), ("tail_length", 0.90), ("belly_z", 0.52), ("paw_width", 0.13)], ""),
    ("bird", "pigeon crow raven parrot", [0.45, 0.13, 0.28], &[("wingspan", 0.90), ("body_length", 0.24), ("head_width", 0.055), ("beak_length", 0.05), ("tail_length", 0.17), ("leg_length", 0.07)], ""),
    ("chair", "seat stool", [0.52, 0.46, 0.90], &[("seat_z", 0.45), ("seat_depth", 0.42), ("seat_thickness", 0.03), ("leg_width", 0.035), ("back_angle_degrees", 8.0), ("armrest_z", 0.66)], ""),
    ("table", "dining desk", [0.80, 1.60, 0.75], &[("top_thickness", 0.03), ("leg_width", 0.06), ("knee_room_z", 0.64), ("top_overhang", 0.05), ("coffee_table_height", 0.42)], ""),
    ("sofa", "couch", [0.92, 2.10, 0.85], &[("seat_z", 0.43), ("seat_depth", 0.56), ("arm_z", 0.62), ("arm_width", 0.18), ("cushion_thickness", 0.15), ("leg_height", 0.10)], ""),
    ("bed", "", [2.10, 1.70, 1.05], &[("mattress_length", 2.0), ("mattress_width", 1.60), ("mattress_thickness", 0.24), ("mattress_top_z", 0.55), ("headboard_z", 1.05), ("pillow_length", 0.65)], ""),
    ("house", "home building cottage villa", [9.0, 11.0, 7.5], &[("wall_height_per_floor", 2.7), ("wall_thickness", 0.30), ("door_height", 2.05), ("door_width", 0.95), ("window_sill_z", 0.90), ("window_width", 1.20), ("window_height", 1.20), ("roof_pitch_degrees", 35.0), ("roof_overhang", 0.45), ("chimney_width", 0.60), ("step_height", 0.17), ("step_depth", 0.28)], ""),
    ("room", "interior kitchen bedroom", [4.0, 5.0, 2.6], &[("door_height", 2.05), ("door_width", 0.86), ("counter_z", 0.91), ("counter_depth", 0.62), ("wall_cabinet_bottom_z", 1.40), ("light_switch_z", 1.10), ("baseboard_height", 0.10)], ""),
    ("tree", "oak", [7.0, 7.0, 10.0], &[("trunk_width", 0.50), ("first_branch_z", 2.4), ("crown_height", 7.6), ("root_flare_width", 0.85)], ""),
    ("airplane", "plane airliner jet", [37.6, 34.1, 11.8], &[("fuselage_width", 3.95), ("wing_root_chord", 6.0), ("wing_tip_chord", 1.6), ("wing_sweep_degrees", 25.0), ("wing_dihedral_degrees", 5.0), ("engine_width", 2.2), ("tail_height", 5.9), ("tailplane_span", 12.5), ("cabin_window_height", 0.34), ("door_height", 1.85)], ""),
    ("fighter jet", "", [15.0, 9.8, 4.9], &[("fuselage_width", 1.5), ("canopy_length", 2.6), ("wing_root_chord", 5.0), ("wing_tip_chord", 1.1), ("tail_height", 3.0), ("nozzle_width", 1.0)], ""),
    ("helicopter", "", [12.9, 2.6, 3.6], &[("rotor_diameter", 10.7), ("cabin_length", 4.0), ("cabin_height", 1.9), ("tail_boom_length", 5.5), ("tail_rotor_diameter", 1.9), ("blade_width", 0.35)], ""),
    ("ship", "boat yacht", [24.0, 6.0, 8.0], &[("deck_z_above_water", 1.8), ("draft", 1.6), ("railing_height", 1.05), ("cabin_height", 2.2)], ""),
    ("sword", "katana blade", [1.0, 0.18, 0.03], &[("blade_length", 0.80), ("blade_width", 0.05), ("blade_thickness", 0.005), ("grip_length", 0.12), ("guard_width", 0.18), ("pommel_width", 0.045)], "The long side lies along the first number."),
    ("rifle", "gun weapon", [0.90, 0.07, 0.26], &[("barrel_diameter", 0.018), ("receiver_length", 0.22), ("receiver_height", 0.07), ("magazine_length", 0.18), ("stock_length", 0.24), ("grip_height", 0.10)], ""),
    ("phone", "smartphone", [0.008, 0.072, 0.15], &[("corner_radius", 0.012), ("bezel", 0.003)], ""),
    ("laptop", "computer", [0.22, 0.31, 0.016], &[("screen_height", 0.20), ("key_width", 0.016), ("keyboard_width", 0.28), ("lid_thickness", 0.005)], ""),
    ("guitar", "", [0.10, 0.38, 1.0], &[("body_length", 0.49), ("waist_width", 0.24), ("neck_width", 0.05), ("sound_hole_width", 0.10), ("scale_length", 0.65)], ""),
    ("bottle", "wine", [0.075, 0.075, 0.30], &[("neck_width", 0.028), ("shoulder_z", 0.19), ("neck_start_z", 0.22)], ""),
    ("mug", "cup", [0.12, 0.085, 0.095], &[("wall_thickness", 0.004), ("handle_thickness", 0.012), ("handle_height", 0.065)], ""),
];

/// A thing's size and parts, or the list of what there is.
pub fn get(name: &str) -> Result<Value, String> {
    let n = name.trim().to_lowercase();
    let words: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    // The whole name first, then as many shared words as possible.
    let score = |t: &Thing| if t.0 == n { 100 } else { t.0.split(' ').chain(t.1.split(' ')).filter(|w| !w.is_empty()).filter(|w| words.contains(w) || words.iter().any(|x| x.strip_suffix('s') == Some(*w))).count() * 2 + usize::from(words.contains(&t.0)) };
    let best = THINGS.iter().rev().max_by_key(|t| score(t)).filter(|t| score(t) > 0);
    let Some(t) = best else { return Err(format!("There are no measurements for \"{name}\". There are: {}. Take the closest one and scale it, or go by what you know.", THINGS.iter().map(|t| t.0).collect::<Vec<_>>().join(", "))) };
    let f = |v: f32| (v as f64 * 1e4).round() / 1e4;
    let mut parts: serde_json::Map<String, Value> = t.3.iter().map(|(k, v)| (k.to_string(), json!(f(*v)))).collect();
    parts.insert("length".into(), json!(f(t.2[0]))); parts.insert("width".into(), json!(f(t.2[1]))); parts.insert("height".into(), json!(f(t.2[2])));
    let mut o = json!({ "thing": t.0, "unit": "meters", "size": parts, "axes": "length runs front to back (Y, front at -Y), width is X, height is Z. Names ending in _z are heights above the floor." });
    if !t.4.is_empty() { o["note"] = json!(t.4); }
    Ok(o)
}

#[cfg(test)]
mod t {
    #[test]
    fn finds_things() {
        assert_eq!(super::get("SUV").unwrap()["thing"], "suv");
        assert_eq!(super::get("a black jeep").unwrap()["thing"], "suv");
        assert_eq!(super::get("dogs").unwrap()["thing"], "dog");
        assert_eq!(super::get("sports car").unwrap()["thing"], "sports car");
        assert!(super::get("quark").unwrap_err().contains("elephant"));
        // A car stands on its wheels: overhangs and wheelbase make its length.
        for n in ["suv", "car", "sports car"] { let s = &super::get(n).unwrap()["size"]; let f = |k: &str| s[k].as_f64().unwrap(); assert!((f("front_overhang") + f("wheelbase") + f("rear_overhang") - f("length")).abs() < 0.011, "{n}"); }
    }
}
