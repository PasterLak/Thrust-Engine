use crate::room::{ASK_BYTES, put_info, read_info};
use crate::wire::Reader;
use crate::{Link, MOST_INFO_BYTES, UdpLink};
use std::hash::{BuildHasher, RandomState};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use thrust_core::{Error, Result};

const SEEK: u8 = 0xED;
const HERE: u8 = 0xEE;
const PORTS: u16 = 4;
const ASK_EVERY: f64 = 1.0;
const FORGOTTEN: f64 = 3.5;
const MOST_PACKETS: usize = 256;
const MOST_GAMES: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reach {
    ThisComputer,
    Network,
}

pub struct LanBeacon {
    link: UdpLink,
    protocol: u32,
    port: u16,
    id: u64,
    info: Vec<u8>,
    packet: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LanGame {
    pub address: SocketAddr,
    pub info: Vec<u8>,
    id: u64,
    heard: f64,
}

pub struct LanSearch {
    link: UdpLink,
    protocol: u32,
    first_port: u16,
    reach: Reach,
    asked: f64,
    games: Vec<LanGame>,
}

fn own_side(reach: Reach) -> IpAddr {
    match reach {
        Reach::ThisComputer => Ipv4Addr::LOCALHOST.into(),
        Reach::Network => Ipv4Addr::UNSPECIFIED.into(),
    }
}

impl LanBeacon {
    pub fn new(first_port: u16, protocol: u32, game_port: u16, info: &[u8], reach: Reach) -> Result<Self> {
        let mut ports = (0..PORTS).filter_map(|step| first_port.checked_add(step));
        let link = ports.find_map(|port| UdpLink::bind((own_side(reach), port)).ok());
        let link = link.ok_or_else(|| Error::new("net.lan", "no free port to be found at"))?;
        let mut beacon = Self {
            link,
            protocol,
            port: game_port,
            id: RandomState::new().hash_one(game_port),
            info: Vec::new(),
            packet: Vec::new(),
        };
        beacon.describe(info)?;
        Ok(beacon)
    }

    pub fn describe(&mut self, info: &[u8]) -> Result<()> {
        if info.len() > MOST_INFO_BYTES {
            return Err(Error::new("net.lan", "too many bytes describe the game"));
        }
        self.info = info.to_vec();
        Ok(())
    }

    pub fn update(&mut self) -> Result<()> {
        let mut bytes = [0; ASK_BYTES];
        for _ in 0..MOST_PACKETS {
            let Some((from, count)) = self.link.receive(&mut bytes)? else {
                break;
            };
            let mut packet = Reader::new(&bytes[..count]);
            let asked = count == ASK_BYTES && packet.byte()? == SEEK && packet.u32()? == self.protocol;
            if !asked {
                continue;
            }
            self.packet.clear();
            self.packet.push(HERE);
            self.packet.extend(self.protocol.to_le_bytes());
            self.packet.extend(self.id.to_le_bytes());
            self.packet.extend(self.port.to_le_bytes());
            put_info(&mut self.packet, &self.info);
            self.link.send(from, &self.packet)?;
        }
        Ok(())
    }
}

impl LanSearch {
    pub fn new(first_port: u16, protocol: u32, reach: Reach) -> Result<Self> {
        let link = UdpLink::bind((own_side(reach), 0))?;
        if reach == Reach::Network {
            link.allow_broadcast()?;
        }
        Ok(Self {
            link,
            protocol,
            first_port,
            reach,
            asked: f64::NEG_INFINITY,
            games: Vec::new(),
        })
    }

    pub fn games(&self) -> &[LanGame] {
        &self.games
    }

    pub fn update(&mut self, now: f64) -> Result<()> {
        if now - self.asked >= ASK_EVERY {
            self.asked = now;
            let mut packet = [0; ASK_BYTES];
            packet[0] = SEEK;
            packet[1..5].copy_from_slice(&self.protocol.to_le_bytes());
            let everyone = (self.reach == Reach::Network).then_some(Ipv4Addr::BROADCAST);
            for port in (0..PORTS).filter_map(|step| self.first_port.checked_add(step)) {
                for ip in [Some(Ipv4Addr::LOCALHOST), everyone].into_iter().flatten() {
                    let _ = self.link.send(SocketAddr::new(ip.into(), port), &packet);
                }
            }
        }
        let mut bytes = [0; ASK_BYTES];
        for _ in 0..MOST_PACKETS {
            let Some((from, count)) = self.link.receive(&mut bytes)? else {
                break;
            };
            let _ = self.hear(now, from, Reader::new(&bytes[..count]));
        }
        self.games.retain(|game| now - game.heard < FORGOTTEN);
        Ok(())
    }

    fn hear(&mut self, now: f64, from: SocketAddr, mut packet: Reader<'_>) -> Result<()> {
        if packet.byte()? != HERE || packet.u32()? != self.protocol {
            return Ok(());
        }
        let id = packet.u64()?;
        let address = SocketAddr::new(from.ip(), packet.u16()?);
        let info = read_info(&mut packet)?;
        if let Some(game) = self.games.iter_mut().find(|game| game.id == id) {
            game.heard = now;
            game.info.clear();
            game.info.extend_from_slice(info);
        } else if self.games.len() < MOST_GAMES {
            self.games.push(LanGame {
                address,
                info: info.to_vec(),
                id,
                heard: now,
            });
        }
        Ok(())
    }
}
