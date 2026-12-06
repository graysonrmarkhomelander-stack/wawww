//! `bs2faith.ini`: where the player lives in the game's memory and how to convert it.
//!
//! Everything game-specific is here, so finding the right numbers never needs a rebuild.

use glam::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Only read the player and log it (to check addresses and calibrate axes).
    Probe,
    /// Run Faith's controller and write the result back into the game.
    Control,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AngleUnit {
    Degrees,
    Radians,
    /// Unreal-style integer rotator, 65536 per turn (stored as i32).
    Unreal,
}

impl AngleUnit {
    pub fn to_rad(self, v: f64) -> f32 {
        match self {
            AngleUnit::Degrees => v.to_radians() as f32,
            AngleUnit::Radians => v as f32,
            AngleUnit::Unreal => (v * std::f64::consts::TAU / 65536.0) as f32,
        }
    }

    pub fn from_rad(self, r: f32) -> f64 {
        let r = r as f64;
        match self {
            AngleUnit::Degrees => r.to_degrees(),
            AngleUnit::Radians => r,
            AngleUnit::Unreal => (r * 65536.0 / std::f64::consts::TAU).round(),
        }
    }
}

/// Cheat Engine style pointer chain. The first offset is added to the module base; every
/// following one is "read a pointer here, then add the offset". The last address is the value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chain(pub Vec<i64>);

impl Chain {
    pub fn parse(s: &str) -> Result<Self, String> {
        let mut v = Vec::new();
        for tok in s.split(',') {
            let t = tok.trim();
            if t.is_empty() {
                return Err(format!("empty offset in chain '{s}'"));
            }
            let (neg, t) = match t.strip_prefix('-') {
                Some(r) => (true, r),
                None => (false, t),
            };
            let n = if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                i64::from_str_radix(h, 16)
            } else {
                t.parse::<i64>()
            }
            .map_err(|_| format!("bad offset '{tok}' in chain '{s}'"))?;
            v.push(if neg { -n } else { n });
        }
        if v.is_empty() {
            return Err("empty chain".into());
        }
        Ok(Chain(v))
    }
}

/// Which game axis feeds each Faith axis (Faith: x right, y up, -z forward; metres).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxisMap {
    pub src: [(usize, f32); 3],
}

impl AxisMap {
    pub fn parse(s: &str) -> Result<Self, String> {
        let parts: Vec<&str> = s.split(',').map(str::trim).collect();
        if parts.len() != 3 {
            return Err(format!("axes needs 3 entries like 'y,z,-x', got '{s}'"));
        }
        let mut src = [(0usize, 1.0f32); 3];
        for (k, p) in parts.iter().enumerate() {
            let (sign, name) = match p.strip_prefix('-') {
                Some(r) => (-1.0, r),
                None => (1.0, *p),
            };
            let i = match name {
                "x" | "X" => 0,
                "y" | "Y" => 1,
                "z" | "Z" => 2,
                _ => return Err(format!("bad axis '{p}' (use x, y, z, optionally with -)")),
            };
            src[k] = (i, sign);
        }
        let mut used = [false; 3];
        for (i, _) in src {
            used[i] = true;
        }
        if used != [true; 3] {
            return Err(format!("axes '{s}' must use x, y and z once each"));
        }
        Ok(Self { src })
    }

    pub fn to_faith(&self, g: Vec3) -> Vec3 {
        Vec3::new(
            self.src[0].1 * g[self.src[0].0],
            self.src[1].1 * g[self.src[1].0],
            self.src[2].1 * g[self.src[2].0],
        )
    }

    pub fn to_game(&self, f: Vec3) -> Vec3 {
        let mut g = Vec3::ZERO;
        for k in 0..3 {
            let (i, s) = self.src[k];
            g[i] = s * f[k];
        }
        g
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LockKind {
    U8,
    U32,
    F32,
}

/// A value written every tick (for example the game's physics mode, to stop it fighting us).
#[derive(Clone, Debug, PartialEq)]
pub struct Lock {
    pub chain: Chain,
    pub kind: LockKind,
    pub value: f64,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub mode: Mode,
    pub hz: f32,
    pub log_path: String,
    /// Module whose base the first offset is relative to (None = the game's main exe).
    pub module: Option<String>,
    pub pos: [Option<Chain>; 3],
    pub vel: [Option<Chain>; 3],
    pub yaw: Option<Chain>,
    pub pitch: Option<Chain>,
    pub angle_unit: AngleUnit,
    /// Game units per metre.
    pub unit_scale: f32,
    pub axes: AxisMap,
    pub yaw_sign: f32,
    pub yaw_offset_deg: f32,
    pub pitch_sign: f32,
    /// Metres the game's position sits above the feet (negative if it is the capsule centre).
    pub pos_offset_up_m: f32,
    /// Control mode without a collision tracer: a floor at the height you start on.
    pub flat_floor: bool,
    pub locks: Vec<Lock>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: Mode::Probe,
            hz: 120.0,
            log_path: "bs2faith.log".into(),
            module: None,
            pos: [None, None, None],
            vel: [None, None, None],
            yaw: None,
            pitch: None,
            angle_unit: AngleUnit::Degrees,
            unit_scale: 52.5,
            axes: AxisMap { src: [(1, 1.0), (2, 1.0), (0, -1.0)] },
            yaw_sign: 1.0,
            yaw_offset_deg: 0.0,
            pitch_sign: 1.0,
            pos_offset_up_m: 0.0,
            flat_floor: true,
            locks: Vec::new(),
        }
    }
}

fn parse_f32(key: &str, v: &str) -> Result<f32, String> {
    v.trim().parse::<f32>().map_err(|_| format!("{key}: '{v}' is not a number"))
}

impl Config {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut c = Config::default();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.split(|ch| ch == ';' || ch == '#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let (k, v) = line
                .split_once('=')
                .ok_or_else(|| format!("line {}: expected key = value", n + 1))?;
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            let at = |e: String| format!("line {}: {e}", n + 1);
            match k.as_str() {
                "mode" => {
                    c.mode = match v.to_ascii_lowercase().as_str() {
                        "probe" => Mode::Probe,
                        "control" => Mode::Control,
                        _ => return Err(at("mode must be probe or control".into())),
                    }
                }
                "hz" => c.hz = parse_f32(&k, v).map_err(at)?.clamp(10.0, 500.0),
                "log" => c.log_path = v.to_string(),
                "module" => c.module = (!v.is_empty()).then(|| v.to_string()),
                "pos_x" | "pos_y" | "pos_z" => {
                    let i = (k.as_bytes()[4] - b'x') as usize;
                    c.pos[i] = Some(Chain::parse(v).map_err(at)?);
                }
                "vel_x" | "vel_y" | "vel_z" => {
                    let i = (k.as_bytes()[4] - b'x') as usize;
                    c.vel[i] = Some(Chain::parse(v).map_err(at)?);
                }
                "yaw" => c.yaw = Some(Chain::parse(v).map_err(at)?),
                "pitch" => c.pitch = Some(Chain::parse(v).map_err(at)?),
                "angle_unit" => {
                    c.angle_unit = match v.to_ascii_lowercase().as_str() {
                        "degrees" => AngleUnit::Degrees,
                        "radians" => AngleUnit::Radians,
                        "unreal" => AngleUnit::Unreal,
                        _ => return Err(at("angle_unit must be degrees, radians or unreal".into())),
                    }
                }
                "unit_scale" => {
                    c.unit_scale = parse_f32(&k, v).map_err(at)?;
                    if c.unit_scale <= 0.0 {
                        return Err(at("unit_scale must be positive".into()));
                    }
                }
                "axes" => c.axes = AxisMap::parse(v).map_err(at)?,
                "yaw_sign" => c.yaw_sign = if parse_f32(&k, v).map_err(at)? < 0.0 { -1.0 } else { 1.0 },
                "pitch_sign" => c.pitch_sign = if parse_f32(&k, v).map_err(at)? < 0.0 { -1.0 } else { 1.0 },
                "yaw_offset_deg" => c.yaw_offset_deg = parse_f32(&k, v).map_err(at)?,
                "pos_offset_up_m" => c.pos_offset_up_m = parse_f32(&k, v).map_err(at)?,
                "flat_floor" => c.flat_floor = matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"),
                "lock" => {
                    let parts: Vec<&str> = v.split('|').map(str::trim).collect();
                    if parts.len() != 3 {
                        return Err(at("lock = chain | u8/u32/f32 | value".into()));
                    }
                    let kind = match parts[1].to_ascii_lowercase().as_str() {
                        "u8" => LockKind::U8,
                        "u32" => LockKind::U32,
                        "f32" => LockKind::F32,
                        _ => return Err(at("lock type must be u8, u32 or f32".into())),
                    };
                    let value = parts[2].parse::<f64>().map_err(|_| at("lock value is not a number".into()))?;
                    c.locks.push(Lock { chain: Chain::parse(parts[0]).map_err(at)?, kind, value });
                }
                other => return Err(at(format!("unknown key '{other}'"))),
            }
        }
        if c.pos.iter().any(Option::is_none) {
            return Err("pos_x, pos_y and pos_z are required".into());
        }
        if c.mode == Mode::Control && (c.yaw.is_none() || c.pitch.is_none()) {
            return Err("control mode also needs yaw and pitch".into());
        }
        Ok(c)
    }

    // --- game <-> Faith conversions -------------------------------------------------------

    /// Game position (game units) to Faith feet (metres, Y up).
    pub fn pos_to_faith(&self, g: Vec3) -> Vec3 {
        let mut f = self.axes.to_faith(g) / self.unit_scale;
        f.y -= self.pos_offset_up_m;
        f
    }

    /// Faith feet to the game's position.
    pub fn pos_to_game(&self, f: Vec3) -> Vec3 {
        let mut f = f;
        f.y += self.pos_offset_up_m;
        self.axes.to_game(f * self.unit_scale)
    }

    /// Faith yaw: radians, positive turns left, 0 looks down -Z.
    pub fn yaw_to_faith(&self, game_rad: f32) -> f32 {
        self.yaw_sign * game_rad + self.yaw_offset_deg.to_radians()
    }

    pub fn yaw_to_game(&self, faith: f32) -> f32 {
        (faith - self.yaw_offset_deg.to_radians()) * self.yaw_sign
    }

    pub fn pitch_to_faith(&self, game_rad: f32) -> f32 {
        self.pitch_sign * game_rad
    }

    pub fn pitch_to_game(&self, faith: f32) -> f32 {
        self.pitch_sign * faith
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: &str = "pos_x=0x10\npos_y=0x14\npos_z=0x18\n";

    #[test]
    fn chain_parses_hex_dec_and_negative() {
        assert_eq!(Chain::parse("0x2D4A10, 0x18, -8, 64").unwrap(), Chain(vec![0x2D4A10, 0x18, -8, 64]));
        assert!(Chain::parse("0x10,,4").is_err());
        assert!(Chain::parse("zz").is_err());
    }

    #[test]
    fn axes_roundtrip_and_validation() {
        let m = AxisMap::parse("y, z, -x").unwrap();
        let g = Vec3::new(10.0, 20.0, 30.0);
        let f = m.to_faith(g);
        assert_eq!(f, Vec3::new(20.0, 30.0, -10.0));
        assert_eq!(m.to_game(f), g);
        assert!(AxisMap::parse("x,x,y").is_err());
        assert!(AxisMap::parse("x,y").is_err());
    }

    #[test]
    fn position_and_angle_roundtrip() {
        let mut c = Config::parse(MIN).unwrap();
        c.pos_offset_up_m = -0.8;
        c.unit_scale = 50.0;
        let g = Vec3::new(1000.0, -250.0, 400.0);
        let back = c.pos_to_game(c.pos_to_faith(g));
        assert!((back - g).length() < 1e-3);
        c.yaw_sign = -1.0;
        c.yaw_offset_deg = 90.0;
        let y = 1.234;
        assert!((c.yaw_to_game(c.yaw_to_faith(y)) - y).abs() < 1e-5);
        assert!((AngleUnit::Unreal.to_rad(AngleUnit::Unreal.from_rad(1.0) ) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn needs_pos_and_control_needs_angles() {
        assert!(Config::parse("mode=probe").is_err());
        assert!(Config::parse(&format!("{MIN}mode=control")).is_err());
        let ok = format!("{MIN}mode=control\nyaw=0x1C\npitch=0x20\nlock=0x40,0x8 | u8 | 0\n; comment\n");
        let c = Config::parse(&ok).unwrap();
        assert_eq!(c.mode, Mode::Control);
        assert_eq!(c.locks.len(), 1);
        assert!(Config::parse(&format!("{MIN}bogus=1")).is_err());
    }
}
