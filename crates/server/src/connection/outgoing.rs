use std::io::IoSlice;
use std::sync::Arc;

use tokio::io::{AsyncWrite, AsyncWriteExt};

use crate::messages::SharedPacket;

const KEPT_CAPACITY: usize = 16 * 1024;
const MOST_SLICES: usize = 64;

#[derive(Default)]
pub struct Outgoing {
    pub bytes: Vec<u8>,
    shared: Vec<(usize, Arc<SharedPacket>)>,
}

impl Outgoing {
    pub fn follow_with(&mut self, packet: Arc<SharedPacket>) {
        self.shared.push((self.bytes.len(), packet));
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub async fn write_to(&mut self, stream: &mut (impl AsyncWrite + Unpin)) -> std::io::Result<()> {
        let mut start = 0;
        for followed in self.shared.chunks(MOST_SLICES) {
            let mut slices = Vec::with_capacity(followed.len() * 2);
            for (end, packet) in followed {
                slices.push(IoSlice::new(&self.bytes[start..*end]));
                slices.push(IoSlice::new(packet.body()));
                start = *end;
            }
            write_slices(stream, &mut slices).await?;
        }
        stream.write_all(&self.bytes[start..]).await?;
        self.shared.clear();
        self.bytes.clear();
        self.bytes.shrink_to(KEPT_CAPACITY);
        Ok(())
    }
}

async fn write_slices(stream: &mut (impl AsyncWrite + Unpin), mut slices: &mut [IoSlice<'_>]) -> std::io::Result<()> {
    IoSlice::advance_slices(&mut slices, 0);
    while !slices.is_empty() {
        match stream.write_vectored(slices).await? {
            0 => return Err(std::io::ErrorKind::WriteZero.into()),
            written => IoSlice::advance_slices(&mut slices, written),
        }
    }
    Ok(())
}
