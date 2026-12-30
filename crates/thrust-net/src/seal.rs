use crate::share::Shares;
use crate::{Link, PACKET_BYTES};
use snow::{Builder, HandshakeState, Keypair, StatelessTransportState};
use std::hash::{BuildHasher, RandomState};
use thrust_core::{Error, Result};

const TO_HOST: &str = "Noise_NK_25519_ChaChaPoly_BLAKE2s";
const IN_CIRCLE: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"thrust-net 1";
const FIRST: u8 = 1;
const REPLY: u8 = 2;
const DATA: u8 = 3;
const PROVE: u8 = 4;
const TAG: usize = 16;
const KEY: usize = 32;
const FIRST_FILL: usize = 16;
const FIRST_BYTES: usize = 1 + KEY + FIRST_FILL + TAG;
const COOKIE: usize = 8;
const PROVEN_BYTES: usize = FIRST_BYTES + COOKIE;
const PROVE_BYTES: usize = 1 + COOKIE + COOKIE;
const REPLY_BYTES: usize = 5 + KEY + 4 + TAG;
const HEAD: usize = 13;
const MOST_SESSIONS: usize = 256;
const PER_ADDRESS: usize = 4;
const MOST_ASKS: usize = 16;
const ASK_AGAIN: f64 = 0.25;
const ASK_ANEW: f64 = 3.0;
const SILENT: f64 = 3.0;
const FORGOTTEN: f64 = 30.0;

pub type Key = [u8; KEY];

#[derive(Clone)]
pub enum Trust {
    Host { private: Key },
    Guest { host: Key },
    Circle { secret: Key },
}

pub struct HostKeys {
    pub private: Key,
    pub public: Key,
}

struct Session<A> {
    address: A,
    own: u32,
    other: u32,
    cipher: StatelessTransportState,
    sent: u64,
    newest: u64,
    seen: u64,
    heard: f64,
    sure: bool,
    first: Key,
    reply: [u8; REPLY_BYTES],
}

struct Ask<A> {
    address: A,
    own: u32,
    begun: f64,
    sent: f64,
    shake: HandshakeState,
    bytes: [u8; PROVEN_BYTES],
    length: usize,
}

pub struct Sealed<L: Link> {
    link: L,
    trust: Trust,
    now: f64,
    swept: f64,
    shares: Shares,
    answered: u64,
    numbers: (RandomState, u64),
    sessions: Vec<Session<L::Address>>,
    asks: Vec<Ask<L::Address>>,
    sending: Box<[u8; HEAD + PACKET_BYTES + TAG]>,
    receiving: Box<[u8; HEAD + PACKET_BYTES + TAG]>,
}

fn failed(error: snow::Error) -> Error {
    Error::new("net.seal", error.to_string())
}

fn pair() -> Result<[Key; 2]> {
    let pattern = TO_HOST.parse().map_err(failed)?;
    let Keypair { private, public } = Builder::new(pattern).generate_keypair().map_err(failed)?;
    let key = |bytes: Vec<u8>| Key::try_from(bytes).map_err(|_| Error::new("net.seal", "a short key"));
    Ok([key(private)?, key(public)?])
}

impl HostKeys {
    pub fn random() -> Result<Self> {
        pair().map(|[private, public]| Self { private, public })
    }
}

impl Trust {
    pub fn random_secret() -> Result<Key> {
        pair().map(|[private, _]| private)
    }

    fn shake(&self, asks: bool) -> Result<HandshakeState> {
        let pattern = match self {
            Self::Circle { .. } => IN_CIRCLE,
            _ => TO_HOST,
        };
        let builder = Builder::new(pattern.parse().map_err(failed)?);
        let builder = builder.prologue(PROLOGUE).map_err(failed)?;
        let builder = match self {
            Self::Host { private } => builder.local_private_key(private),
            Self::Guest { host } => builder.remote_public_key(host),
            Self::Circle { secret } => builder.psk(0, secret),
        };
        let builder = builder.map_err(failed)?;
        if asks {
            builder.build_initiator()
        } else {
            builder.build_responder()
        }
        .map_err(failed)
    }
}

impl<A> Session<A> {
    fn is_new(&self, number: u64) -> bool {
        number > self.newest || (self.newest - number < 64 && self.seen >> (self.newest - number) & 1 == 0)
    }

    fn note(&mut self, number: u64) {
        if number > self.newest {
            self.seen = self.seen.unbounded_shl((number - self.newest).min(64) as u32);
            self.newest = number;
        }
        self.seen |= 1 << (self.newest - number);
    }
}

impl<L: Link> Sealed<L> {
    pub fn new(link: L, trust: Trust) -> Self {
        Self {
            link,
            trust,
            now: 0.0,
            swept: 0.0,
            shares: Shares::new(),
            answered: 0,
            numbers: (RandomState::new(), 0),
            sessions: Vec::new(),
            asks: Vec::new(),
            sending: Box::new([0; HEAD + PACKET_BYTES + TAG]),
            receiving: Box::new([0; HEAD + PACKET_BYTES + TAG]),
        }
    }

    pub fn inner(&mut self) -> &mut L {
        &mut self.link
    }

    pub fn into_inner(self) -> L {
        self.link
    }

    pub fn answered(&self) -> u64 {
        self.answered
    }

    pub fn is_sealed(&self, address: L::Address) -> bool {
        self.sessions
            .iter()
            .any(|session| session.address == address && session.sure)
    }

    fn number(&mut self) -> u32 {
        loop {
            self.numbers.1 += 1;
            let number = self.numbers.0.hash_one(self.numbers.1) as u32;
            let known = self.sessions.iter().map(|session| session.own);
            if !known
                .chain(self.asks.iter().map(|ask| ask.own))
                .any(|own| own == number)
            {
                return number;
            }
        }
    }

    fn ask(&mut self, to: L::Address) -> Result<()> {
        if matches!(self.trust, Trust::Host { .. }) {
            return Ok(());
        }
        self.asks.retain(|ask| self.now - ask.begun < ASK_ANEW);
        let place = match self.asks.iter().position(|ask| ask.address == to) {
            Some(place) => place,
            None => {
                if self.asks.len() == MOST_ASKS {
                    self.asks.remove(0);
                }
                let own = self.number();
                let mut shake = self.trust.shake(true)?;
                let mut fill = [0; FIRST_FILL];
                fill[..4].copy_from_slice(&own.to_le_bytes());
                let mut bytes = [FIRST; PROVEN_BYTES];
                shake.write_message(&fill, &mut bytes[1..]).map_err(failed)?;
                self.asks.push(Ask {
                    address: to,
                    own,
                    begun: self.now,
                    sent: f64::NEG_INFINITY,
                    shake,
                    bytes,
                    length: FIRST_BYTES,
                });
                self.asks.len() - 1
            }
        };
        let ask = &mut self.asks[place];
        if self.now - ask.sent >= ASK_AGAIN {
            ask.sent = self.now;
            self.link.send(to, &ask.bytes[..ask.length])?;
        }
        Ok(())
    }

    fn make_room(&mut self, address: L::Address) -> bool {
        let oldest = |sessions: &[Session<L::Address>], fits: &dyn Fn(&Session<L::Address>) -> bool| {
            let fitting = sessions.iter().enumerate().filter(|(_, session)| fits(session));
            fitting
                .min_by(|(_, a), (_, b)| a.sure.cmp(&b.sure).then(a.heard.total_cmp(&b.heard)))
                .map(|(place, _)| place)
        };
        let own = |session: &Session<L::Address>| session.address == address;
        if self.sessions.iter().filter(|session| own(session)).count() >= PER_ADDRESS
            && let Some(place) = oldest(&self.sessions, &own)
        {
            self.sessions.swap_remove(place);
        }
        if self.sessions.len() < MOST_SESSIONS {
            return true;
        }
        let Some(place) = oldest(&self.sessions, &|session| !session.sure) else {
            return false;
        };
        self.sessions.swap_remove(place);
        true
    }

    fn answer(&mut self, from: L::Address, count: usize) -> Result<()> {
        if matches!(self.trust, Trust::Guest { .. }) || ![FIRST_BYTES, PROVEN_BYTES].contains(&count) {
            return Ok(());
        }
        let message = &self.receiving[1..FIRST_BYTES];
        let mut first = [0; KEY];
        first.copy_from_slice(&message[..KEY]);
        let known = |session: &&Session<_>| session.address == from && session.first == first;
        if let Some(session) = self.sessions.iter().find(known) {
            return self.link.send(from, &session.reply);
        }
        let cookie = self.receiving[FIRST_BYTES..count].first_chunk::<COOKIE>();
        let proven = cookie.is_some_and(|cookie| {
            self.shares
                .is_proven(self.now, &from, u64::from_le_bytes(*cookie))
        });
        if proven {
            if !self.shares.take_proven(self.now, self.link.origin(from)) {
                return Ok(());
            }
        } else if !self.shares.take_stranger(self.now) {
            let mut packet = [PROVE; PROVE_BYTES];
            packet[1..=COOKIE].copy_from_slice(&first[..COOKIE]);
            let cookie = self.shares.cookie(self.now, &from);
            packet[1 + COOKIE..].copy_from_slice(&cookie.to_le_bytes());
            return self.link.send(from, &packet);
        }
        self.answered += 1;
        let mut shake = self.trust.shake(false)?;
        let mut fill = [0; FIRST_FILL];
        shake.read_message(message, &mut fill).map_err(failed)?;
        let other = u32::from_le_bytes([fill[0], fill[1], fill[2], fill[3]]);
        let own = self.number();
        let mut reply = [REPLY; REPLY_BYTES];
        reply[1..5].copy_from_slice(&other.to_le_bytes());
        shake
            .write_message(&own.to_le_bytes(), &mut reply[5..])
            .map_err(failed)?;
        let cipher = shake.into_stateless_transport_mode().map_err(failed)?;
        if !self.make_room(from) {
            return Ok(());
        }
        self.sessions.push(Session {
            address: from,
            own,
            other,
            cipher,
            sent: 0,
            newest: 0,
            seen: 1,
            heard: self.now,
            sure: false,
            first,
            reply,
        });
        self.link.send(from, &reply)
    }

    fn prove(&mut self, from: L::Address, count: usize) -> Result<()> {
        if count != PROVE_BYTES {
            return Ok(());
        }
        let (asked, cookie) = self.receiving[1..count].split_at(COOKIE);
        let own = |ask: &&mut Ask<_>| ask.address == from && ask.bytes[1..=COOKIE] == *asked;
        let Some(ask) = self.asks.iter_mut().find(own) else {
            return Ok(());
        };
        if ask.length == PROVEN_BYTES && ask.bytes[FIRST_BYTES..] == *cookie {
            return Ok(());
        }
        ask.bytes[FIRST_BYTES..].copy_from_slice(cookie);
        ask.length = PROVEN_BYTES;
        ask.sent = self.now;
        self.link.send(from, &ask.bytes)
    }

    fn agree(&mut self, from: L::Address, count: usize) -> Result<()> {
        if count != REPLY_BYTES {
            return Ok(());
        }
        let bytes = &self.receiving[..count];
        let own = u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
        let asked = |ask: &Ask<_>| ask.own == own && ask.address == from;
        let Some(place) = self.asks.iter().position(asked) else {
            return Ok(());
        };
        let mut other = [0; 4];
        let shake = &mut self.asks[place].shake;
        shake.read_message(&bytes[5..], &mut other).map_err(failed)?;
        let ask = self.asks.swap_remove(place);
        let cipher = ask.shake.into_stateless_transport_mode().map_err(failed)?;
        if self.make_room(from) {
            self.sessions.push(Session {
                address: from,
                own,
                other: u32::from_le_bytes(other),
                cipher,
                sent: 0,
                newest: 0,
                seen: 1,
                heard: self.now,
                sure: true,
                first: [0; KEY],
                reply: [0; REPLY_BYTES],
            });
        }
        Ok(())
    }

    fn open(&mut self, from: L::Address, count: usize, into: &mut [u8]) -> Option<usize> {
        let (head, sealed) = self.receiving[1..count].split_first_chunk::<4>()?;
        let (number, sealed) = sealed.split_first_chunk::<8>()?;
        let (own, number) = (u32::from_le_bytes(*head), u64::from_le_bytes(*number));
        let mut sessions = self.sessions.iter_mut();
        let session = sessions.find(|session| session.own == own && session.address == from)?;
        if !session.is_new(number) {
            return None;
        }
        let size = session.cipher.read_message(number, sealed, into).ok()?;
        session.note(number);
        session.heard = self.now;
        session.sure = true;
        Some(size)
    }
}

impl<L: Link> Link for Sealed<L> {
    type Address = L::Address;

    fn origin(&self, address: L::Address) -> u64 {
        self.link.origin(address)
    }

    fn pass_time(&mut self, now: f64) {
        self.now = now;
        self.link.pass_time(now);
        if now - self.swept >= 1.0 {
            self.swept = now;
            self.sessions.retain(|session| {
                let patience = if session.sure { FORGOTTEN } else { SILENT };
                now - session.heard < patience
            });
        }
    }

    fn send(&mut self, to: L::Address, bytes: &[u8]) -> Result<()> {
        if bytes.len() > PACKET_BYTES {
            return Err(Error::new("net.seal", "a packet is too large"));
        }
        let mut best: Option<&mut Session<L::Address>> = None;
        for session in &mut self.sessions {
            let newer = best.as_ref().is_none_or(|best| session.heard > best.heard);
            if session.address == to && session.sure && newer {
                best = Some(session);
            }
        }
        let Some(session) = best else {
            return self.ask(to);
        };
        session.sent += 1;
        let packet = &mut self.sending[..];
        packet[0] = DATA;
        packet[1..5].copy_from_slice(&session.other.to_le_bytes());
        packet[5..HEAD].copy_from_slice(&session.sent.to_le_bytes());
        let size = session
            .cipher
            .write_message(session.sent, bytes, &mut packet[HEAD..])
            .map_err(failed)?;
        let silent = self.now - session.heard > SILENT;
        self.link.send(to, &self.sending[..HEAD + size])?;
        if silent { self.ask(to) } else { Ok(()) }
    }

    fn receive(&mut self, into: &mut [u8]) -> Result<Option<(L::Address, usize)>> {
        while let Some((from, count)) = self.link.receive(&mut self.receiving[..])? {
            match self.receiving[..count].first() {
                Some(&FIRST) => drop(self.answer(from, count)),
                Some(&PROVE) => drop(self.prove(from, count)),
                Some(&REPLY) => drop(self.agree(from, count)),
                Some(&DATA) => {
                    if let Some(size) = self.open(from, count, into) {
                        return Ok(Some((from, size)));
                    }
                }
                _ => {}
            }
        }
        Ok(None)
    }
}
