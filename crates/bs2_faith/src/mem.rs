//! Reading and writing the game's memory through pointer chains.

use crate::config::{AngleUnit, Chain, Lock, LockKind};

/// Abstract memory so the logic can be tested without a game. On Windows the real one is
/// `win::ProcMem`, which checks every page before touching it so a bad address returns
/// `false` instead of crashing the game.
pub trait Memory {
    fn read(&self, addr: usize, out: &mut [u8]) -> bool;
    fn write(&self, addr: usize, data: &[u8]) -> bool;
}

/// Follow a chain to the final address (see [`Chain`]).
pub fn resolve(mem: &dyn Memory, base: usize, chain: &Chain) -> Option<usize> {
    let mut it = chain.0.iter();
    let first = *it.next()?;
    let mut addr = usize::try_from((base as i64).checked_add(first)?).ok()?;
    for off in it {
        let mut b = [0u8; 8];
        if !mem.read(addr, &mut b) {
            return None;
        }
        let p = u64::from_le_bytes(b) as usize;
        if p < 0x10000 {
            return None; // null or tiny: not a pointer
        }
        addr = usize::try_from((p as i64).checked_add(*off)?).ok()?;
    }
    Some(addr)
}

pub fn read_f32(mem: &dyn Memory, addr: usize) -> Option<f32> {
    let mut b = [0u8; 4];
    mem.read(addr, &mut b).then(|| f32::from_le_bytes(b)).filter(|v| v.is_finite())
}

pub fn write_f32(mem: &dyn Memory, addr: usize, v: f32) -> bool {
    mem.write(addr, &v.to_le_bytes())
}

pub fn read_i32(mem: &dyn Memory, addr: usize) -> Option<i32> {
    let mut b = [0u8; 4];
    mem.read(addr, &mut b).then(|| i32::from_le_bytes(b))
}

pub fn write_i32(mem: &dyn Memory, addr: usize, v: i32) -> bool {
    mem.write(addr, &v.to_le_bytes())
}

pub fn read_f32_at(mem: &dyn Memory, base: usize, chain: &Chain) -> Option<f32> {
    read_f32(mem, resolve(mem, base, chain)?)
}

pub fn write_f32_at(mem: &dyn Memory, base: usize, chain: &Chain, v: f32) -> bool {
    resolve(mem, base, chain).is_some_and(|a| write_f32(mem, a, v))
}

/// An angle in radians, whatever the game stores (f32 degrees/radians or an i32 rotator).
pub fn read_angle_at(mem: &dyn Memory, base: usize, chain: &Chain, unit: AngleUnit) -> Option<f32> {
    let a = resolve(mem, base, chain)?;
    let raw = match unit {
        AngleUnit::Unreal => read_i32(mem, a)? as f64,
        _ => read_f32(mem, a)? as f64,
    };
    Some(unit.to_rad(raw))
}

pub fn write_angle_at(mem: &dyn Memory, base: usize, chain: &Chain, unit: AngleUnit, rad: f32) -> bool {
    let Some(a) = resolve(mem, base, chain) else { return false };
    let raw = unit.from_rad(rad);
    match unit {
        AngleUnit::Unreal => write_i32(mem, a, raw as i64 as i32),
        _ => write_f32(mem, a, raw as f32),
    }
}

pub fn apply_lock(mem: &dyn Memory, base: usize, lock: &Lock) -> bool {
    let Some(a) = resolve(mem, base, &lock.chain) else { return false };
    match lock.kind {
        LockKind::U8 => mem.write(a, &[lock.value as u8]),
        LockKind::U32 => mem.write(a, &(lock.value as u32).to_le_bytes()),
        LockKind::F32 => write_f32(mem, a, lock.value as f32),
    }
}

/// A small fake address space for tests: addresses are indices into the buffer.
#[cfg(test)]
pub struct FakeMemory(pub std::cell::RefCell<Vec<u8>>);

#[cfg(test)]
impl FakeMemory {
    pub fn new(size: usize) -> Self {
        Self(std::cell::RefCell::new(vec![0; size]))
    }
    pub fn put_f32(&self, addr: usize, v: f32) {
        self.0.borrow_mut()[addr..addr + 4].copy_from_slice(&v.to_le_bytes());
    }
    pub fn put_u64(&self, addr: usize, v: u64) {
        self.0.borrow_mut()[addr..addr + 8].copy_from_slice(&v.to_le_bytes());
    }
    pub fn get_f32(&self, addr: usize) -> f32 {
        f32::from_le_bytes(self.0.borrow()[addr..addr + 4].try_into().unwrap())
    }
}

#[cfg(test)]
impl Memory for FakeMemory {
    fn read(&self, addr: usize, out: &mut [u8]) -> bool {
        let m = self.0.borrow();
        match m.get(addr..addr + out.len()) {
            Some(s) => {
                out.copy_from_slice(s);
                true
            }
            None => false,
        }
    }
    fn write(&self, addr: usize, data: &[u8]) -> bool {
        let mut m = self.0.borrow_mut();
        match m.get_mut(addr..addr + data.len()) {
            Some(s) => {
                s.copy_from_slice(data);
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_pointer_chain() {
        let m = FakeMemory::new(0x30000);
        // base 0x100: [0x100+0x10] -> 0x20000, then +0x24 holds the value.
        m.put_u64(0x110, 0x20000);
        m.put_f32(0x20024, 12.5);
        let chain = Chain(vec![0x10, 0x24]);
        assert_eq!(read_f32_at(&m, 0x100, &chain), Some(12.5));
        assert!(write_f32_at(&m, 0x100, &chain, -3.0));
        assert_eq!(m.get_f32(0x20024), -3.0);
    }

    #[test]
    fn bad_pointers_return_none() {
        let m = FakeMemory::new(0x1000);
        m.put_u64(0x10, 0); // null
        assert_eq!(resolve(&m, 0, &Chain(vec![0x10, 4])), None);
        m.put_u64(0x10, 0xFFFF_FFFF_0000); // outside the buffer
        let a = resolve(&m, 0, &Chain(vec![0x10, 4])).unwrap();
        assert_eq!(read_f32(&m, a), None);
    }

    #[test]
    fn angle_unreal_roundtrip() {
        let m = FakeMemory::new(0x100);
        let c = Chain(vec![0x20]);
        assert!(write_angle_at(&m, 0, &c, AngleUnit::Unreal, 1.0));
        let r = read_angle_at(&m, 0, &c, AngleUnit::Unreal).unwrap();
        assert!((r - 1.0).abs() < 1e-3);
    }
}
