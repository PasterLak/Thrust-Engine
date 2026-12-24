use crate::{failed, pose};
use openxr as xr;
use thrust_core::{Pose, Result};

const TOUCH: &str = "/interaction_profiles/oculus/touch_controller";
const INDEX: &str = "/interaction_profiles/valve/index_controller";
const SIMPLE: &str = "/interaction_profiles/khr/simple_controller";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hand {
    pub grip: Option<Pose>,
    pub aim: Option<Pose>,
    pub trigger: f32,
    pub squeeze: f32,
    pub stick: [f32; 2],
    pub primary: bool,
    pub secondary: bool,
    pub stick_pressed: bool,
    pub menu: bool,
}

pub(crate) struct Hands {
    set: xr::ActionSet,
    sides: [xr::Path; 2],
    spaces: [[xr::Space; 2]; 2],
    trigger: xr::Action<f32>,
    squeeze: xr::Action<f32>,
    stick: xr::Action<xr::Vector2f>,
    primary: xr::Action<bool>,
    secondary: xr::Action<bool>,
    stick_pressed: xr::Action<bool>,
    menu: xr::Action<bool>,
    haptic: xr::Action<xr::Haptic>,
}

impl Hands {
    pub fn new(instance: &xr::Instance, session: &xr::Session<xr::Vulkan>) -> Result<Self> {
        Self::create(instance, session).map_err(failed("controllers"))
    }

    fn create(instance: &xr::Instance, session: &xr::Session<xr::Vulkan>) -> xr::Result<Self> {
        let set = instance.create_action_set("hands", "Hands", 0)?;
        let sides = [
            instance.string_to_path(xr::USER_HAND_LEFT)?,
            instance.string_to_path(xr::USER_HAND_RIGHT)?,
        ];
        let grip = set.create_action::<xr::Posef>("grip", "Hand", &sides)?;
        let aim = set.create_action::<xr::Posef>("aim", "Aim", &sides)?;
        let space =
            |action: &xr::Action<xr::Posef>, side| action.create_space(session, side, xr::Posef::IDENTITY);
        let hands = Self {
            spaces: [
                [space(&grip, sides[0])?, space(&aim, sides[0])?],
                [space(&grip, sides[1])?, space(&aim, sides[1])?],
            ],
            trigger: set.create_action("trigger", "Trigger", &sides)?,
            squeeze: set.create_action("squeeze", "Squeeze", &sides)?,
            stick: set.create_action("stick", "Stick", &sides)?,
            primary: set.create_action("primary", "First button", &sides)?,
            secondary: set.create_action("secondary", "Second button", &sides)?,
            stick_pressed: set.create_action("stick_pressed", "Press stick", &sides)?,
            menu: set.create_action("menu", "Menu", &sides)?,
            haptic: set.create_action("haptic", "Vibration", &sides)?,
            sides,
            set,
        };
        let touch = [
            "trigger/value",
            "squeeze/value",
            "x/click",
            "y/click",
            "a/click",
            "b/click",
        ];
        let index = [
            "trigger/value",
            "squeeze/value",
            "a/click",
            "b/click",
            "a/click",
            "b/click",
        ];
        for (profile, names) in [(TOUCH, Some(touch)), (INDEX, Some(index)), (SIMPLE, None)] {
            hands.suggest(instance, [&grip, &aim], profile, names)?;
        }
        session.attach_action_sets(&[&hands.set])?;
        Ok(hands)
    }

    fn suggest(
        &self,
        instance: &xr::Instance,
        [grip, aim]: [&xr::Action<xr::Posef>; 2],
        profile: &str,
        names: Option<[&str; 6]>,
    ) -> xr::Result<()> {
        let mut bindings = Vec::new();
        for (side, user) in [xr::USER_HAND_LEFT, xr::USER_HAND_RIGHT].into_iter().enumerate() {
            let input = |name: &str| instance.string_to_path(&format!("{user}/input/{name}"));
            bindings.push(xr::Binding::new(grip, input("grip/pose")?));
            bindings.push(xr::Binding::new(aim, input("aim/pose")?));
            let haptic = instance.string_to_path(&format!("{user}/output/haptic"))?;
            bindings.push(xr::Binding::new(&self.haptic, haptic));
            let Some(names) = names else {
                bindings.push(xr::Binding::new(&self.trigger, input("select/click")?));
                bindings.push(xr::Binding::new(&self.menu, input("menu/click")?));
                continue;
            };
            bindings.push(xr::Binding::new(&self.trigger, input(names[0])?));
            bindings.push(xr::Binding::new(&self.squeeze, input(names[1])?));
            bindings.push(xr::Binding::new(&self.stick, input("thumbstick")?));
            bindings.push(xr::Binding::new(&self.stick_pressed, input("thumbstick/click")?));
            bindings.push(xr::Binding::new(&self.primary, input(names[2 + side * 2])?));
            bindings.push(xr::Binding::new(&self.secondary, input(names[3 + side * 2])?));
            if profile == TOUCH && side == 0 {
                bindings.push(xr::Binding::new(&self.menu, input("menu/click")?));
            }
        }
        match instance.suggest_interaction_profile_bindings(instance.string_to_path(profile)?, &bindings) {
            Err(xr::sys::Result::ERROR_PATH_UNSUPPORTED) => Ok(()),
            result => result,
        }
    }

    pub fn read(
        &self,
        session: &xr::Session<xr::Vulkan>,
        base: &xr::Space,
        time: xr::Time,
    ) -> Result<[Hand; 2]> {
        session
            .sync_actions(&[xr::ActiveActionSet::new(&self.set)])
            .map_err(failed("read controllers"))?;
        let read = |side| {
            self.hand(session, base, time, side)
                .map_err(failed("read a controller"))
        };
        Ok([read(0)?, read(1)?])
    }

    fn hand(
        &self,
        session: &xr::Session<xr::Vulkan>,
        base: &xr::Space,
        time: xr::Time,
        side: usize,
    ) -> xr::Result<Hand> {
        let path = self.sides[side];
        let pressed = |action: &xr::Action<bool>| Ok(action.state(session, path)?.current_state);
        let [grip, aim] = &self.spaces[side];
        let stick = self.stick.state(session, path)?.current_state;
        Ok(Hand {
            grip: locate(grip, base, time)?,
            aim: locate(aim, base, time)?,
            trigger: self.trigger.state(session, path)?.current_state,
            squeeze: self.squeeze.state(session, path)?.current_state,
            stick: [stick.x, stick.y],
            primary: pressed(&self.primary)?,
            secondary: pressed(&self.secondary)?,
            stick_pressed: pressed(&self.stick_pressed)?,
            menu: pressed(&self.menu)?,
        })
    }

    pub fn pulse(
        &self,
        session: &xr::Session<xr::Vulkan>,
        side: Side,
        strength: f32,
        seconds: f32,
    ) -> Result<()> {
        let event = xr::HapticVibration::new()
            .amplitude(strength.clamp(0.0, 1.0))
            .frequency(xr::FREQUENCY_UNSPECIFIED)
            .duration(xr::Duration::from_nanos((f64::from(seconds) * 1e9) as i64));
        self.haptic
            .apply_feedback(session, self.sides[side as usize], &event)
            .map_err(failed("vibrate"))
    }
}

fn locate(space: &xr::Space, base: &xr::Space, time: xr::Time) -> xr::Result<Option<Pose>> {
    let found = space.locate(base, time)?;
    let needed = xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::ORIENTATION_VALID;
    Ok(found.location_flags.contains(needed).then(|| pose(found.pose)))
}
