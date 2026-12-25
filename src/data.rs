//! Little-endian access to a .pck image. Out-of-range reads return 0, so bad pointers never panic.

pub const BASE: u32 = 0x0680_0000;
pub const HDR: usize = 0x80;
pub const ALLOC_HDR: usize = 144;

#[derive(Clone, Copy)]
pub struct Pck<'a>(pub &'a [u8]);

impl<'a> Pck<'a> {
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn u8(&self, o: usize) -> u8 {
        self.0.get(o).copied().unwrap_or(0)
    }
    fn arr<const N: usize>(&self, o: usize) -> [u8; N] {
        o.checked_add(N)
            .and_then(|end| self.0.get(o..end))
            .and_then(|s| s.try_into().ok())
            .unwrap_or([0; N])
    }
    pub fn u16(&self, o: usize) -> u16 {
        u16::from_le_bytes(self.arr(o))
    }
    pub fn u32(&self, o: usize) -> u32 {
        u32::from_le_bytes(self.arr(o))
    }
    pub fn f32(&self, o: usize) -> f32 {
        f32::from_le_bytes(self.arr(o))
    }
    pub fn vec3(&self, o: usize) -> bevy::math::Vec3 {
        bevy::math::Vec3::new(self.f32(o), self.f32(o + 4), self.f32(o + 8))
    }
    /// Game address -> file offset.
    pub fn offset(&self, address: u32) -> Option<usize> {
        let off = address.checked_sub(BASE)? as usize + HDR;
        (off < self.len()).then_some(off)
    }
    /// Follows the pointer stored at `o`.
    pub fn ptr(&self, o: usize) -> Option<usize> {
        self.offset(self.u32(o))
    }
    pub fn name(&self, o: usize) -> Option<String> {
        let s = self.0.get(o..(o + 48).min(self.len()))?;
        let s = s.split(|&b| b == 0).next()?;
        (s.len() >= 3 && s.iter().all(|b| b.is_ascii_graphic())).then(|| String::from_utf8_lossy(s).into_owned())
    }
}
