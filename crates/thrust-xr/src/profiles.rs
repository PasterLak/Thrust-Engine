use openxr as xr;

pub(crate) const SIMPLE: &str = "/interaction_profiles/khr/simple_controller";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Input {
    Grip,
    Aim,
    Haptic,
    Trigger,
    Squeeze,
    Stick,
    StickPressed,
    Pad,
    PadPressed,
    Primary,
    Secondary,
    Menu,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Letters {
    Missing,
    Same,
    Split,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Missing,
    Left,
    Both,
}

pub(crate) struct Profile {
    pub path: &'static str,
    trigger: &'static str,
    squeeze: Option<&'static str>,
    stick: Option<&'static str>,
    pad: bool,
    letters: Letters,
    menu: Menu,
}

const CLICKED: &str = "squeeze/click";
const PRESSED: &str = "squeeze/value";

const fn sticks(
    path: &'static str,
    squeeze: &'static str,
    pad: bool,
    letters: Letters,
    menu: Menu,
) -> Profile {
    Profile {
        path,
        trigger: "trigger/value",
        squeeze: Some(squeeze),
        stick: Some("thumbstick"),
        pad,
        letters,
        menu,
    }
}

pub(crate) const PROFILES: [Profile; 12] = [
    sticks(
        "/interaction_profiles/oculus/touch_controller",
        PRESSED,
        false,
        Letters::Split,
        Menu::Left,
    ),
    sticks(
        "/interaction_profiles/valve/index_controller",
        PRESSED,
        false,
        Letters::Same,
        Menu::Missing,
    ),
    sticks(
        "/interaction_profiles/hp/mixed_reality_controller",
        PRESSED,
        false,
        Letters::Split,
        Menu::Both,
    ),
    sticks(
        "/interaction_profiles/microsoft/motion_controller",
        CLICKED,
        true,
        Letters::Missing,
        Menu::Both,
    ),
    sticks(
        "/interaction_profiles/htc/vive_cosmos_controller",
        CLICKED,
        false,
        Letters::Split,
        Menu::Left,
    ),
    sticks(
        "/interaction_profiles/htc/vive_focus3_controller",
        PRESSED,
        false,
        Letters::Split,
        Menu::Left,
    ),
    sticks(
        "/interaction_profiles/bytedance/pico_neo3_controller",
        PRESSED,
        false,
        Letters::Split,
        Menu::Both,
    ),
    sticks(
        "/interaction_profiles/bytedance/pico4_controller",
        PRESSED,
        false,
        Letters::Split,
        Menu::Left,
    ),
    sticks(
        "/interaction_profiles/bytedance/pico_ultra_controller_bd",
        PRESSED,
        false,
        Letters::Split,
        Menu::Left,
    ),
    sticks(
        "/interaction_profiles/varjo/xr-4_controller",
        CLICKED,
        false,
        Letters::Same,
        Menu::Left,
    ),
    Profile {
        path: "/interaction_profiles/htc/vive_controller",
        trigger: "trigger/value",
        squeeze: Some(CLICKED),
        stick: Some("trackpad"),
        pad: true,
        letters: Letters::Missing,
        menu: Menu::Both,
    },
    Profile {
        path: SIMPLE,
        trigger: "select/click",
        squeeze: None,
        stick: None,
        pad: false,
        letters: Letters::Missing,
        menu: Menu::Both,
    },
];

impl Profile {
    pub fn clicked(&self) -> Option<Self> {
        (self.squeeze == Some(PRESSED)).then_some(Self {
            squeeze: Some(CLICKED),
            ..*self
        })
    }

    pub fn inputs(&self, side: usize) -> Vec<(Input, String)> {
        let user = [xr::USER_HAND_LEFT, xr::USER_HAND_RIGHT][side];
        let mut found = vec![(Input::Haptic, format!("{user}/output/haptic"))];
        let mut add = |input, name: &str| found.push((input, format!("{user}/input/{name}")));
        add(Input::Grip, "grip/pose");
        add(Input::Aim, "aim/pose");
        add(Input::Trigger, self.trigger);
        if let Some(squeeze) = self.squeeze {
            add(Input::Squeeze, squeeze);
        }
        if let Some(stick) = self.stick {
            add(Input::Stick, stick);
        }
        if self.stick == Some("thumbstick") {
            add(Input::StickPressed, "thumbstick/click");
        }
        if self.pad {
            add(Input::Pad, "trackpad");
            add(Input::PadPressed, "trackpad/click");
        }
        let letters = match (self.letters, side) {
            (Letters::Missing, _) => None,
            (Letters::Split, 0) => Some(["x/click", "y/click"]),
            _ => Some(["a/click", "b/click"]),
        };
        if let Some([primary, secondary]) = letters {
            add(Input::Primary, primary);
            add(Input::Secondary, secondary);
        }
        if self.menu == Menu::Both || self.menu == Menu::Left && side == 0 {
            add(Input::Menu, "menu/click");
        }
        found
    }
}

pub(crate) fn ask_for_controllers(offered: &xr::ExtensionSet, wanted: &mut xr::ExtensionSet) {
    wanted.ext_hp_mixed_reality_controller = offered.ext_hp_mixed_reality_controller;
    wanted.htc_vive_cosmos_controller_interaction = offered.htc_vive_cosmos_controller_interaction;
    wanted.htc_vive_focus3_controller_interaction = offered.htc_vive_focus3_controller_interaction;
    wanted.bd_controller_interaction = offered.bd_controller_interaction;
    wanted.bd_ultra_controller_interaction = offered.bd_ultra_controller_interaction;
    wanted.varjo_xr4_controller_interaction = offered.varjo_xr4_controller_interaction;
}

const PAD_EDGE: f32 = 0.4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PadButton {
    Primary,
    Secondary,
    Stick,
}

pub(crate) fn pad_button(place: [f32; 2]) -> PadButton {
    let [across, up] = place;
    if up.abs() < PAD_EDGE || across.abs() > up.abs() {
        PadButton::Stick
    } else if up < 0.0 {
        PadButton::Primary
    } else {
        PadButton::Secondary
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_controller_offers_what_a_hand_needs_at_most_once() {
        for profile in &PROFILES {
            for side in 0..2 {
                let inputs = profile.inputs(side);
                let has = |input| inputs.iter().filter(|(own, _)| *own == input).count();
                for input in [Input::Grip, Input::Aim, Input::Haptic, Input::Trigger] {
                    assert_eq!(has(input), 1, "{} {input:?}", profile.path);
                }
                if profile.path != SIMPLE {
                    for input in [Input::Squeeze, Input::Stick] {
                        assert_eq!(has(input), 1, "{} {input:?}", profile.path);
                    }
                    assert_eq!(has(Input::Primary) + has(Input::Pad), 1, "{}", profile.path);
                }
                println!("{}", profile.path);
                inputs.iter().for_each(|(_, path)| println!("  {path}"));
            }
        }
    }

    #[test]
    fn a_pressed_trackpad_stands_in_for_the_buttons() {
        assert_eq!(pad_button([0.0, -0.8]), PadButton::Primary);
        assert_eq!(pad_button([0.1, 0.8]), PadButton::Secondary);
        assert_eq!(pad_button([0.0, 0.1]), PadButton::Stick);
        assert_eq!(pad_button([0.9, -0.5]), PadButton::Stick);
    }
}
