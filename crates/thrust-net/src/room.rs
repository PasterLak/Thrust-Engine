use crate::wire::{Reader, broken, put_varint};
use std::fmt::{Display, Formatter, Result as Written, Write};
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::str::FromStr;
use thrust_core::{Error, Result};

pub const MOST_INFO_BYTES: usize = 128;
pub const MOST_MEMBERS: usize = 8;
pub(crate) const RELAY_HEAD: usize = 5;
pub(crate) const ASK_BYTES: usize = 256;

pub(crate) mod say {
    pub const ASK: u8 = 0xE1;
    pub const MARK: u8 = 0xE2;
    pub const OPEN: u8 = 0xE3;
    pub const JOIN: u8 = 0xE4;
    pub const KEEP: u8 = 0xE5;
    pub const LEAVE: u8 = 0xE6;
    pub const LIST: u8 = 0xE7;
    pub const ROOM: u8 = 0xE8;
    pub const ROOMS: u8 = 0xE9;
    pub const NO: u8 = 0xEA;
    pub const RELAY: u8 = 0xEB;
    pub const POKE: u8 = 0xEC;
}

const LETTERS: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const CODE_LETTERS: u32 = 6;
const PREFIX: [u16; 6] = [0xfd74, 0x6872, 0x7573, 0x7400, 0, 0];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RoomCode(u32);

impl RoomCode {
    pub(crate) fn new(bits: u64) -> Self {
        Self(bits as u32 & ((1 << (5 * CODE_LETTERS)) - 1))
    }

    pub(crate) fn bits(self) -> u32 {
        self.0
    }
}

impl Display for RoomCode {
    fn fmt(&self, out: &mut Formatter<'_>) -> Written {
        (0..CODE_LETTERS)
            .rev()
            .try_for_each(|place| out.write_char(LETTERS[(self.0 >> (5 * place)) as usize & 31].into()))
    }
}

impl FromStr for RoomCode {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let wrong = || Error::new("net.code", format!("{text} is not a room code"));
        let letters = text.bytes().filter(|letter| !matches!(letter, b' ' | b'-'));
        let (mut bits, mut count) = (0, 0);
        for letter in letters {
            let place = LETTERS
                .iter()
                .position(|known| *known == letter.to_ascii_uppercase())
                .ok_or_else(wrong)?;
            bits = (bits << 5 | place as u64) & u64::from(u32::MAX);
            count += 1;
        }
        if count == CODE_LETTERS {
            Ok(Self::new(bits))
        } else {
            Err(wrong())
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Listing {
    pub code: RoomCode,
    pub members: u8,
    pub seats: u8,
    pub info: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub seat: u8,
    pub id: u32,
    pub public: SocketAddr,
    pub local: Option<SocketAddr>,
}

pub(crate) fn stand_in(id: u32) -> SocketAddr {
    let [a, b, c, d, e, f] = PREFIX;
    let ip = Ipv6Addr::new(a, b, c, d, e, f, (id >> 16) as u16, id as u16);
    SocketAddr::new(ip.into(), 1)
}

pub(crate) fn member(address: SocketAddr) -> Option<u32> {
    let IpAddr::V6(ip) = address.ip() else {
        return None;
    };
    let [a, b, c, d, e, f, high, low] = ip.segments();
    ([a, b, c, d, e, f] == PREFIX).then_some(u32::from(high) << 16 | u32::from(low))
}

pub(crate) fn put_address(out: &mut Vec<u8>, address: Option<SocketAddr>) {
    match address.map(|address| (address.ip(), address.port())) {
        None => out.push(0),
        Some((IpAddr::V4(ip), port)) => {
            out.push(4);
            out.extend(ip.octets());
            out.extend(port.to_le_bytes());
        }
        Some((IpAddr::V6(ip), port)) => {
            out.push(6);
            out.extend(ip.octets());
            out.extend(port.to_le_bytes());
        }
    }
}

pub(crate) fn read_address(packet: &mut Reader<'_>) -> Result<Option<SocketAddr>> {
    let ip: IpAddr = match packet.byte()? {
        0 => return Ok(None),
        4 => <[u8; 4]>::try_from(packet.take(4)?).map_err(|_| broken())?.into(),
        6 => <[u8; 16]>::try_from(packet.take(16)?)
            .map_err(|_| broken())?
            .into(),
        _ => return Err(broken()),
    };
    Ok(Some(SocketAddr::new(ip, packet.u16()?)))
}

pub(crate) fn put_info(out: &mut Vec<u8>, info: &[u8]) {
    put_varint(out, info.len() as u32);
    out.extend_from_slice(info);
}

pub(crate) fn read_info<'a>(packet: &mut Reader<'a>) -> Result<&'a [u8]> {
    let count = packet.varint()? as usize;
    if count > MOST_INFO_BYTES {
        return Err(broken());
    }
    packet.take(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_addresses_survive() -> Result<()> {
        for bits in [0, 1, 0x3fff_ffff, 0x1234_5678] {
            let code = RoomCode::new(bits);
            let text = code.to_string();
            assert_eq!((text.len(), text.to_lowercase().parse()?), (6, code));
            assert_eq!(
                format!("{}-{}", &text[..3], &text[3..]).parse::<RoomCode>()?,
                code
            );
        }
        assert!("ABC".parse::<RoomCode>().is_err() && "ABCDE0".parse::<RoomCode>().is_err());
        assert_eq!(member(stand_in(0xdead_beef)), Some(0xdead_beef));
        for text in ["1.2.3.4:5", "[2001:db8::1]:65535"] {
            let address = text.parse().ok();
            let mut bytes = Vec::new();
            put_address(&mut bytes, address);
            assert!(address.is_some() && read_address(&mut Reader::new(&bytes))? == address);
        }
        Ok(())
    }
}
