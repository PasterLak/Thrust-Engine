use std::collections::VecDeque;
use std::fmt::Debug;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use thrust_core::Result;

pub trait Link {
    type Address: Copy + Eq + Hash + Debug;

    fn pass_time(&mut self, _now: f64) {}
    fn send(&mut self, to: Self::Address, bytes: &[u8]) -> Result<()>;
    fn receive(&mut self, into: &mut [u8]) -> Result<Option<(Self::Address, usize)>>;

    fn origin(&self, address: Self::Address) -> u64 {
        let mut hash = DefaultHasher::new();
        address.hash(&mut hash);
        hash.finish()
    }
}

pub(crate) fn network(ip: IpAddr) -> u64 {
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.to_bits().into(),
        IpAddr::V6(ip) => (ip.to_bits() >> 64) as u64,
    }
}

type Queue = VecDeque<(u32, Vec<u8>)>;
type Queues = Mutex<Vec<Queue>>;

#[derive(Clone, Default)]
pub struct LoopNet {
    queues: Arc<Queues>,
}

pub struct LoopLink {
    queues: Arc<Queues>,
    own: u32,
}

fn open(queues: &Queues) -> MutexGuard<'_, Vec<Queue>> {
    queues.lock().unwrap_or_else(PoisonError::into_inner)
}

impl LoopNet {
    pub fn link(&self) -> LoopLink {
        let mut queues = open(&self.queues);
        queues.push(VecDeque::new());
        LoopLink {
            queues: self.queues.clone(),
            own: queues.len() as u32 - 1,
        }
    }
}

impl LoopLink {
    pub fn address(&self) -> u32 {
        self.own
    }
}

impl Link for LoopLink {
    type Address = u32;

    fn send(&mut self, to: u32, bytes: &[u8]) -> Result<()> {
        if let Some(queue) = open(&self.queues).get_mut(to as usize) {
            queue.push_back((self.own, bytes.to_vec()));
        }
        Ok(())
    }

    fn receive(&mut self, into: &mut [u8]) -> Result<Option<(u32, usize)>> {
        let next = open(&self.queues)[self.own as usize].pop_front();
        Ok(next.map(|(from, bytes)| {
            let count = bytes.len().min(into.len());
            into[..count].copy_from_slice(&bytes[..count]);
            (from, count)
        }))
    }
}

#[cfg(not(target_family = "wasm"))]
mod udp {
    use super::{Link, network};
    use std::io::ErrorKind;
    use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
    use thrust_core::{Error, Result};

    pub struct UdpLink {
        socket: UdpSocket,
    }

    impl UdpLink {
        pub fn bind(address: impl ToSocketAddrs) -> Result<Self> {
            let socket = UdpSocket::bind(address).map_err(Error::wrap("net.bind", "open a UDP port"))?;
            socket
                .set_nonblocking(true)
                .map_err(Error::wrap("net.bind", "do not wait for packets"))?;
            Ok(Self { socket })
        }

        pub(crate) fn allow_broadcast(&self) -> Result<()> {
            self.socket
                .set_broadcast(true)
                .map_err(Error::wrap("net.bind", "speak to the whole network"))
        }

        pub fn local_toward(&self, other: SocketAddr) -> Option<SocketAddr> {
            let any = if other.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
            let probe = UdpSocket::bind(any).ok()?;
            probe.connect(other).ok()?;
            let ip = probe.local_addr().ok()?.ip();
            Some(SocketAddr::new(ip, self.address().ok()?.port()))
        }

        pub fn address(&self) -> Result<SocketAddr> {
            self.socket
                .local_addr()
                .map_err(Error::wrap("net.bind", "own address"))
        }
    }

    impl Link for UdpLink {
        type Address = SocketAddr;

        fn origin(&self, address: SocketAddr) -> u64 {
            network(address.ip())
        }

        fn send(&mut self, to: SocketAddr, bytes: &[u8]) -> Result<()> {
            match self.socket.send_to(bytes, to) {
                Err(error) if error.kind() == ErrorKind::InvalidInput => {
                    Err(Error::wrap("net.send", to)(error))
                }
                _ => Ok(()),
            }
        }

        fn receive(&mut self, into: &mut [u8]) -> Result<Option<(SocketAddr, usize)>> {
            for _ in 0..64 {
                match self.socket.recv_from(into) {
                    Ok((count, from)) => return Ok(Some((from, count))),
                    Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(None),
                    Err(_) => {}
                }
            }
            Ok(None)
        }
    }
}

#[cfg(not(target_family = "wasm"))]
pub use udp::UdpLink;
