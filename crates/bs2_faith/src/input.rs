//! Turning key state into `faith_move::Input`.

use faith_move::Input;
use glam::Vec2;

/// Raw held state of the keys we use. The platform layer fills this in.
#[derive(Clone, Copy, Debug, Default)]
pub struct Keys {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub crouch: bool,
    pub turn: bool,
    pub melee: bool,
    pub toggle: bool,
}

/// Edge detection between polls.
#[derive(Default)]
pub struct InputBuilder {
    prev: Keys,
}

impl InputBuilder {
    /// Returns the controller input and whether the toggle key was just pressed.
    pub fn build(&mut self, k: Keys) -> (Input, bool) {
        let axis = |neg: bool, pos: bool| (pos as i32 - neg as i32) as f32;
        let strafe = axis(k.left, k.right);
        let mut mv = Vec2::new(strafe, axis(k.back, k.forward));
        if mv.length() > 1.0 {
            mv = mv.normalize();
        }
        let p = self.prev;
        let input = Input {
            move_axis: mv,
            jump_pressed: k.jump && !p.jump,
            jump_held: k.jump,
            crouch_pressed: k.crouch && !p.crouch,
            crouch_held: k.crouch,
            turn_pressed: k.turn && !p.turn,
            melee_pressed: k.melee && !p.melee,
            strafe_raw: strafe,
            ..Input::default()
        };
        let toggled = k.toggle && !p.toggle;
        self.prev = k;
        (input, toggled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_fire_once_and_diagonals_clamp() {
        let mut b = InputBuilder::default();
        let k = Keys { forward: true, right: true, jump: true, ..Keys::default() };
        let (i, _) = b.build(k);
        assert!(i.jump_pressed && i.jump_held);
        assert!((i.move_axis.length() - 1.0).abs() < 1e-5);
        assert_eq!(i.strafe_raw, 1.0);
        let (i, _) = b.build(k);
        assert!(!i.jump_pressed && i.jump_held);
        let (_, t) = b.build(Keys { toggle: true, ..k });
        assert!(t);
        let (_, t) = b.build(Keys { toggle: true, ..k });
        assert!(!t);
    }
}
