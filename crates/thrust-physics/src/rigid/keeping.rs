use super::RigidBodies;
use thrust_core::{Error, Fnv, Result};

const MAGIC: [u8; 8] = *b"THRUSTRB";
const FORMAT: u32 = 1;
const SOLVER: &str = "0.36.1";
const HEAD: usize = 24;

fn kind() -> u32 {
    let sum = Fnv::default()
        .write(&FORMAT.to_le_bytes())
        .write(SOLVER.as_bytes());
    sum.finish() as u32
}

fn head(body: &[u8]) -> [u8; HEAD] {
    let mut head = [0; HEAD];
    head[..8].copy_from_slice(&MAGIC);
    head[8..12].copy_from_slice(&kind().to_le_bytes());
    head[16..].copy_from_slice(&Fnv::default().write(body).finish().to_le_bytes());
    head
}

impl RigidBodies {
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut bytes = postcard::to_extend(self, vec![0; HEAD])
            .map_err(|error| Error::new("physics.bytes", error.to_string()))?;
        let head = head(&bytes[HEAD..]);
        bytes[..HEAD].copy_from_slice(&head);
        Ok(bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let refuse = |text: &str| Error::new("physics.bytes", text.to_owned());
        let (start, body) = bytes
            .split_at_checked(HEAD)
            .filter(|(start, _)| start[..8] == MAGIC)
            .ok_or_else(|| refuse("these are no bytes of a physical world"))?;
        let wanted = head(body);
        if start[..16] != wanted[..16] {
            return Err(refuse("the physical world was kept by another version"));
        }
        if start != wanted {
            return Err(refuse("the bytes of the physical world are damaged"));
        }
        let (world, rest) =
            postcard::take_from_bytes::<Self>(body).map_err(|error| refuse(&error.to_string()))?;
        if !rest.is_empty() {
            return Err(refuse("the bytes of the physical world are damaged"));
        }
        Ok(world)
    }
}

#[cfg(test)]
mod tests;
