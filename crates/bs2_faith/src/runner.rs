//! One tick of the mod, with no platform code in it: read the game, run Faith, write back.
//!
//! The game thread and this one both touch the player, so this is the "phase 1" design: good
//! enough to check addresses and feel the physics on a flat floor. Phase 3 replaces the timer
//! with a hook on the game's own per-frame player update so the two never race.

use crate::config::{Config, Mode};
use crate::mem::{self, Memory};
use crate::world::{flat_floor, TraceWorld, Tracer};
use faith_move::{BoxWorld, Controller, Input, Tuning};
use glam::Vec3;

fn wrap_pi(a: f32) -> f32 {
    let t = std::f32::consts::TAU;
    (a + std::f32::consts::PI).rem_euclid(t) - std::f32::consts::PI
}

struct Active {
    ctrl: Controller,
    floor: Option<BoxWorld>,
    /// The yaw/pitch (Faith space) we last wrote, so the next tick can tell how far the
    /// player's mouse moved the view since.
    yaw_written: f32,
    pitch_written: f32,
}

pub struct Runner {
    cfg: Config,
    active: Option<Active>,
    enabled: bool,
    probe_clock: f32,
    last_probe_pos: Option<Vec3>,
    read_fail_clock: f32,
}

impl Runner {
    pub fn new(cfg: Config) -> Self {
        let enabled = cfg.mode == Mode::Control;
        Self { cfg, active: None, enabled, probe_clock: 0.0, last_probe_pos: None, read_fail_clock: 0.0 }
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn is_driving(&self) -> bool {
        self.active.is_some()
    }

    pub fn tick(
        &mut self,
        dt: f32,
        mem: &dyn Memory,
        base: usize,
        input: &Input,
        toggle: bool,
        tracer: Option<&dyn Tracer>,
        log: &mut dyn FnMut(String),
    ) {
        if toggle && self.cfg.mode == Mode::Control {
            self.enabled = !self.enabled;
            self.active = None;
            log(format!("control {}", if self.enabled { "ON" } else { "OFF" }));
        }
        let Some(pos) = self.read_pos(mem, base) else {
            self.read_fail_clock += dt;
            if self.read_fail_clock > 5.0 {
                self.read_fail_clock = 0.0;
                log("cannot read the player position: check pos_x/pos_y/pos_z and the module".into());
            }
            self.active = None;
            return;
        };
        self.read_fail_clock = 0.0;
        match self.cfg.mode {
            Mode::Probe => self.probe(dt, mem, base, pos, input, log),
            Mode::Control if self.enabled => self.drive(dt, mem, base, pos, input, tracer, log),
            Mode::Control => {}
        }
    }

    fn read_pos(&self, mem: &dyn Memory, base: usize) -> Option<Vec3> {
        let p = &self.cfg.pos;
        Some(Vec3::new(
            mem::read_f32_at(mem, base, p[0].as_ref()?)?,
            mem::read_f32_at(mem, base, p[1].as_ref()?)?,
            mem::read_f32_at(mem, base, p[2].as_ref()?)?,
        ))
    }

    fn read_angles(&self, mem: &dyn Memory, base: usize) -> Option<(f32, f32)> {
        let u = self.cfg.angle_unit;
        Some((
            mem::read_angle_at(mem, base, self.cfg.yaw.as_ref()?, u)?,
            mem::read_angle_at(mem, base, self.cfg.pitch.as_ref()?, u)?,
        ))
    }

    fn probe(&mut self, dt: f32, mem: &dyn Memory, base: usize, pos: Vec3, input: &Input, log: &mut dyn FnMut(String)) {
        self.probe_clock += dt;
        if self.probe_clock < 0.5 {
            return;
        }
        let span = self.probe_clock;
        self.probe_clock = 0.0;
        let faith = self.cfg.pos_to_faith(pos);
        let mut line = format!(
            "raw=({:.2},{:.2},{:.2}) faith_m=({:.3},{:.3},{:.3})",
            pos.x, pos.y, pos.z, faith.x, faith.y, faith.z
        );
        let yaw = self.read_angles(mem, base).map(|(y, p)| (self.cfg.yaw_to_faith(y), p));
        if let Some((fy, p)) = yaw {
            line += &format!(" yaw_deg={:.1} pitch_deg={:.1}", fy.to_degrees(), p.to_degrees());
        }
        if let Some(prev) = self.last_probe_pos {
            let d = faith - prev;
            let speed = Vec3::new(d.x, 0.0, d.z).length() / span;
            line += &format!(" speed_m_s={speed:.2}");
            // Calibration: walking forward, the direction of travel should match the yaw.
            if let (true, Some((fy, _))) = (speed > 1.0 && input.move_axis.y > 0.5 && input.move_axis.x == 0.0, yaw) {
                let heading = (-d.x).atan2(-d.z);
                line += &format!(" heading_minus_yaw_deg={:.1}", wrap_pi(heading - fy).to_degrees());
            }
        }
        self.last_probe_pos = Some(faith);
        log(line);
    }

    fn drive(
        &mut self,
        dt: f32,
        mem: &dyn Memory,
        base: usize,
        pos: Vec3,
        input: &Input,
        tracer: Option<&dyn Tracer>,
        log: &mut dyn FnMut(String),
    ) {
        let Some((gyaw, gpitch)) = self.read_angles(mem, base) else { return };
        let (fyaw, fpitch) = (self.cfg.yaw_to_faith(gyaw), self.cfg.pitch_to_faith(gpitch));
        if self.active.is_none() {
            let feet = self.cfg.pos_to_faith(pos);
            let floor = (tracer.is_none() && self.cfg.flat_floor).then(|| flat_floor(feet.y));
            log(format!("control started at faith feet=({:.2},{:.2},{:.2})", feet.x, feet.y, feet.z));
            self.active = Some(Active {
                ctrl: Controller::new(Tuning::default(), feet, fyaw),
                floor,
                yaw_written: fyaw,
                pitch_written: fpitch,
            });
        }
        let a = self.active.as_mut().unwrap();
        let mut inp = *input;
        inp.look.x = wrap_pi(fyaw - a.yaw_written);
        inp.look.y = fpitch - a.pitch_written;
        let dt = dt.clamp(0.0, 1.0 / 30.0);
        match (tracer, a.floor.as_ref()) {
            (Some(t), _) => a.ctrl.step(dt, &inp, &TraceWorld(t)),
            (None, Some(f)) => a.ctrl.step(dt, &inp, f),
            (None, None) => a.ctrl.step(dt, &inp, &BoxWorld::default()),
        }
        a.yaw_written = a.ctrl.yaw;
        a.pitch_written = a.ctrl.pitch;
        let out = self.cfg.pos_to_game(a.ctrl.feet);
        let c = &self.cfg;
        let ok = [
            mem::write_f32_at(mem, base, c.pos[0].as_ref().unwrap(), out.x),
            mem::write_f32_at(mem, base, c.pos[1].as_ref().unwrap(), out.y),
            mem::write_f32_at(mem, base, c.pos[2].as_ref().unwrap(), out.z),
        ];
        if !ok.iter().all(|&b| b) {
            log("writing the position failed".into());
        }
        // Stop the game's own physics from adding its movement on top of ours.
        for v in c.vel.iter().flatten() {
            mem::write_f32_at(mem, base, v, 0.0);
        }
        mem::write_angle_at(mem, base, c.yaw.as_ref().unwrap(), c.angle_unit, c.yaw_to_game(a.ctrl.yaw));
        mem::write_angle_at(mem, base, c.pitch.as_ref().unwrap(), c.angle_unit, c.pitch_to_game(a.ctrl.pitch));
        for l in &c.locks {
            mem::apply_lock(mem, base, l);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mem::FakeMemory;

    // Fake player: floats at 0x100.. (pos), 0x120 yaw (deg), 0x124 pitch (deg).
    const INI: &str = "mode=control\nunit_scale=100\naxes=x,y,z\npos_x=0x100\npos_y=0x104\npos_z=0x108\nyaw=0x120\npitch=0x124\n";

    fn setup(ini: &str) -> (FakeMemory, Runner) {
        let m = FakeMemory::new(0x400);
        m.put_f32(0x100, 0.0);
        m.put_f32(0x104, 200.0); // 2 m up in game units
        m.put_f32(0x108, 0.0);
        (m, Runner::new(Config::parse(ini).unwrap()))
    }

    fn run(r: &mut Runner, m: &FakeMemory, n: usize, input: &Input) {
        for _ in 0..n {
            r.tick(1.0 / 120.0, m, 0, input, false, None, &mut |_| {});
        }
    }

    #[test]
    fn falls_to_the_start_height_floor_and_stays() {
        let (m, mut r) = setup(INI);
        run(&mut r, &m, 120, &Input::default());
        // The floor is at the height we started on, so it stays at 200 game units.
        assert!((m.get_f32(0x104) - 200.0).abs() < 1.0, "y = {}", m.get_f32(0x104));
        assert!(r.is_driving());
    }

    #[test]
    fn forward_input_moves_down_negative_z_in_faith_space() {
        let (m, mut r) = setup(INI);
        run(&mut r, &m, 60, &Input::default());
        let z0 = m.get_f32(0x108);
        let fwd = Input { move_axis: glam::Vec2::new(0.0, 1.0), ..Input::default() };
        run(&mut r, &m, 240, &fwd);
        let z1 = m.get_f32(0x108);
        assert!(z1 < z0 - 100.0, "z {z0} -> {z1}");
        assert!(m.get_f32(0x104) > 190.0);
    }

    #[test]
    fn mouse_turn_is_followed() {
        let (m, mut r) = setup(INI);
        run(&mut r, &m, 10, &Input::default());
        m.put_f32(0x120, 90.0); // the game turned the view 90 degrees left
        run(&mut r, &m, 1, &Input::default());
        let yaw = m.get_f32(0x120);
        assert!((yaw - 90.0).abs() < 1.0, "yaw written back = {yaw}");
    }

    #[test]
    fn probe_mode_never_writes() {
        let (m, mut r) = setup(&INI.replace("control", "probe"));
        let mut lines = Vec::new();
        for _ in 0..130 {
            r.tick(1.0 / 120.0, &m, 0, &Input::default(), false, None, &mut |s| lines.push(s));
        }
        assert!(!lines.is_empty() && lines[0].contains("faith_m="));
        assert_eq!(m.get_f32(0x104), 200.0);
        assert!(!r.is_driving());
    }

    #[test]
    fn unreadable_position_is_reported_not_fatal() {
        let ini = INI.replace("0x100", "0x9000");
        let (m, mut r) = setup(&ini);
        let mut lines = Vec::new();
        for _ in 0..700 {
            r.tick(1.0 / 120.0, &m, 0, &Input::default(), false, None, &mut |s| lines.push(s));
        }
        assert_eq!(lines.len(), 1);
        assert!(!r.is_driving());
    }
}
