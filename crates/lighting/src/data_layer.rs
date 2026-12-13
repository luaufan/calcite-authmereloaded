use std::sync::{Arc, LazyLock};

pub const LAYER_BYTES: usize = 2048;
const PLANE_BYTES: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataLayer {
    data: Option<Arc<[u8; LAYER_BYTES]>>,
    default: u8,
}

impl Default for DataLayer {
    fn default() -> Self {
        DataLayer::filled(0)
    }
}

impl DataLayer {
    pub fn filled(value: u8) -> DataLayer {
        DataLayer { data: None, default: value }
    }

    pub fn from_bytes(bytes: [u8; LAYER_BYTES]) -> DataLayer {
        DataLayer::from_shared(Arc::new(bytes))
    }

    pub fn from_shared(bytes: Arc<[u8; LAYER_BYTES]>) -> DataLayer {
        DataLayer { data: Some(bytes), default: 0 }
    }

    pub fn shared(&self) -> Arc<[u8; LAYER_BYTES]> {
        match &self.data {
            Some(data) => Arc::clone(data),
            None => Arc::clone(filled_array(self.default)),
        }
    }

    pub(crate) fn share_uniform(&mut self) {
        let Some(data) = &self.data else {
            return;
        };
        let first = data[0];
        if first >> 4 != first & 15 {
            return;
        }
        let filled = filled_array(first);
        if !Arc::ptr_eq(data, filled) && **data == **filled {
            self.data = Some(Arc::clone(filled));
        }
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> u8 {
        self.get_index((y << 8 | z << 4 | x) as usize)
    }

    pub fn set(&mut self, x: i32, y: i32, z: i32, value: u8) {
        self.set_index((y << 8 | z << 4 | x) as usize, value);
    }

    pub(crate) fn get_index(&self, index: usize) -> u8 {
        match &self.data {
            Some(data) => data[index >> 1] >> (4 * (index & 1)) & 15,
            None => self.default,
        }
    }

    pub(crate) fn set_index(&mut self, index: usize, value: u8) {
        write_nibble(self.data_mut(), index, value);
    }

    pub fn fill(&mut self, value: u8) {
        self.default = value;
        self.data = None;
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

    pub fn data_mut(&mut self) -> &mut [u8; LAYER_BYTES] {
        let default = self.default;
        Arc::make_mut(self.data.get_or_insert_with(|| Arc::new([default | default << 4; LAYER_BYTES])))
    }

    pub fn to_bytes(&self) -> [u8; LAYER_BYTES] {
        match &self.data {
            Some(data) => **data,
            None => [self.default | self.default << 4; LAYER_BYTES],
        }
    }

    pub fn raw(&self) -> Option<&[u8; LAYER_BYTES]> {
        self.data.as_deref()
    }

    pub fn is_definitely_filled_with(&self, value: u8) -> bool {
        self.data.is_none() && self.default == value
    }

    pub fn is_empty(&self) -> bool {
        self.is_definitely_filled_with(0)
    }

    pub(crate) fn repeat_first_plane(&self) -> DataLayer {
        let Some(data) = &self.data else {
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

fn write_nibble(data: &mut [u8; LAYER_BYTES], index: usize, value: u8) {
    let shift = 4 * (index & 1);
    let byte = &mut data[index >> 1];
    *byte = *byte & !(15 << shift) | (value & 15) << shift;
}
