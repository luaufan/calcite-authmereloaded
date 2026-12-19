use std::sync::{Arc, LazyLock};

pub const LAYER_BYTES: usize = 2048;
const PLANE_BYTES: usize = 128;

#[derive(Clone, Debug)]
enum Backing {
    Uniform(u8),
    Owned(Box<[u8; LAYER_BYTES]>),
    Shared(Arc<[u8; LAYER_BYTES]>),
}

#[derive(Clone, Debug)]
pub struct DataLayer {
    backing: Backing,
}

impl PartialEq for DataLayer {
    fn eq(&self, other: &Self) -> bool {
        match (&self.backing, &other.backing) {
            (Backing::Uniform(a), Backing::Uniform(b)) => a == b,
            (Backing::Uniform(_), _) | (_, Backing::Uniform(_)) => false,
            _ => self.raw() == other.raw(),
        }
    }
}

impl Eq for DataLayer {}

impl Default for DataLayer {
    fn default() -> Self {
        DataLayer::filled(0)
    }
}

impl DataLayer {
    pub fn filled(value: u8) -> DataLayer {
        DataLayer { backing: Backing::Uniform(value) }
    }

    pub fn from_bytes(bytes: [u8; LAYER_BYTES]) -> DataLayer {
        DataLayer { backing: Backing::Owned(Box::new(bytes)) }
    }

    pub fn from_shared(bytes: Arc<[u8; LAYER_BYTES]>) -> DataLayer {
        DataLayer { backing: Backing::Shared(bytes) }
    }

    pub fn shared(&self) -> Arc<[u8; LAYER_BYTES]> {
        match &self.backing {
            Backing::Uniform(default) => Arc::clone(filled_array(*default)),
            Backing::Owned(bytes) => Arc::new(**bytes),
            Backing::Shared(data) => Arc::clone(data),
        }
    }

    pub(crate) fn share_uniform(&mut self) {
        let slice: &[u8; LAYER_BYTES] = match &self.backing {
            Backing::Uniform(_) => return,
            Backing::Owned(bytes) => bytes,
            Backing::Shared(data) => data,
        };
        let first = slice[0];
        if first >> 4 == first & 15 {
            let filled = filled_array(first);
            let already = matches!(&self.backing, Backing::Shared(data) if Arc::ptr_eq(data, filled));
            if !already && *slice == **filled {
                self.backing = Backing::Shared(Arc::clone(filled));
                return;
            }
        }
        if let Backing::Owned(_) = &self.backing {
            let owned = std::mem::replace(&mut self.backing, Backing::Uniform(0));
            if let Backing::Owned(bytes) = owned {
                self.backing = Backing::Shared(Arc::from(bytes));
            }
        }
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> u8 {
        self.get_index((y << 8 | z << 4 | x) as usize)
    }

    pub fn set(&mut self, x: i32, y: i32, z: i32, value: u8) {
        self.set_index((y << 8 | z << 4 | x) as usize, value);
    }

    #[inline(always)]
    pub(crate) fn get_index(&self, index: usize) -> u8 {
        match &self.backing {
            Backing::Uniform(default) => *default,
            Backing::Owned(data) => data[index >> 1] >> (4 * (index & 1)) & 15,
            Backing::Shared(data) => data[index >> 1] >> (4 * (index & 1)) & 15,
        }
    }

    #[inline(always)]
    pub(crate) fn set_index(&mut self, index: usize, value: u8) {
        write_nibble(self.data_mut(), index, value);
    }

    pub fn fill(&mut self, value: u8) {
        self.backing = Backing::Uniform(value);
    }

    pub(crate) fn set_all(&mut self, value: u8) {
        self.data_mut().fill(value | value << 4);
    }

    pub(crate) fn set_column(&mut self, x: i32, z: i32, from_y: i32, to_y: i32, value: u8) {
        let data = self.data_mut();
        for y in from_y..=to_y {
            write_nibble(data, (y << 8 | z << 4 | x) as usize, value);
        }
    }

    #[inline(always)]
    pub fn data_mut(&mut self) -> &mut [u8; LAYER_BYTES] {
        if !matches!(self.backing, Backing::Owned(_)) {
            self.promote_owned();
        }
        match &mut self.backing {
            Backing::Owned(bytes) => bytes,
            _ => unreachable!(),
        }
    }

    #[cold]
    fn promote_owned(&mut self) {
        let owned = match &self.backing {
            Backing::Uniform(default) => Box::new([*default | *default << 4; LAYER_BYTES]),
            Backing::Shared(arc) => Box::new(**arc),
            Backing::Owned(_) => return,
        };
        self.backing = Backing::Owned(owned);
    }

    pub fn to_bytes(&self) -> [u8; LAYER_BYTES] {
        match &self.backing {
            Backing::Uniform(default) => [*default | *default << 4; LAYER_BYTES],
            Backing::Owned(data) => **data,
            Backing::Shared(data) => **data,
        }
    }

    pub fn raw(&self) -> Option<&[u8; LAYER_BYTES]> {
        match &self.backing {
            Backing::Uniform(_) => None,
            Backing::Owned(data) => Some(data),
            Backing::Shared(data) => Some(data),
        }
    }

    pub fn is_definitely_filled_with(&self, value: u8) -> bool {
        matches!(self.backing, Backing::Uniform(default) if default == value)
    }

    pub fn is_empty(&self) -> bool {
        self.is_definitely_filled_with(0)
    }

    pub(crate) fn repeat_first_plane(&self) -> DataLayer {
        let Some(data) = self.raw() else {
            return self.clone();
        };
        let mut bytes = [0; LAYER_BYTES];
        for plane in bytes.as_chunks_mut::<PLANE_BYTES>().0 {
            plane.copy_from_slice(&data[..PLANE_BYTES]);
        }
        DataLayer::from_bytes(bytes)
    }
}

fn filled_array(value: u8) -> &'static Arc<[u8; LAYER_BYTES]> {
    static FILLED: LazyLock<[Arc<[u8; LAYER_BYTES]>; 16]> =
        LazyLock::new(|| std::array::from_fn(|value| Arc::new([(value as u8) * 17; LAYER_BYTES])));
    &FILLED[usize::from(value & 15)]
}

#[inline(always)]
fn write_nibble(data: &mut [u8; LAYER_BYTES], index: usize, value: u8) {
    let shift = 4 * (index & 1);
    let byte = &mut data[index >> 1];
    *byte = *byte & !(15 << shift) | (value & 15) << shift;
}
