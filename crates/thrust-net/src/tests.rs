use crate::line::Line;
use crate::wire::{Reader, put_signed, put_varint};
use crate::{MOST_LETTER_BYTES, MOST_RECORDS, Shot};
use thrust_core::Random;

fn scramble(shot: &Shot, random: &mut Random, tick: u32) -> Shot {
    let mut next = Shot::default();
    next.clear(tick);
    for record in shot.records() {
        let mut bytes = record.bytes.to_vec();
        match random.index(8) {
            0 => continue,
            1 | 2 if !bytes.is_empty() => {
                let place = random.index(bytes.len());
                bytes[place] = random.next_u64() as u8;
            }
            3 => bytes.push(7),
            _ => {}
        }
        next.put(record.id, record.kind, &bytes);
    }
    for _ in 0..random.index(12) {
        let bytes: Vec<u8> = (0..random.index(30)).map(|_| random.next_u64() as u8).collect();
        next.put(random.index(5000) as u32, random.index(3) as u8, &bytes);
    }
    next.seal();
    next
}

#[test]
fn numbers_survive_the_wire() {
    let mut bytes = Vec::new();
    let values = [0, 1, 127, 128, 300, 65535, u32::MAX - 1, u32::MAX];
    let signed = [0, -1, 1, i32::MIN, i32::MAX, -64, 64];
    values.iter().for_each(|value| put_varint(&mut bytes, *value));
    signed.iter().for_each(|value| put_signed(&mut bytes, *value));
    let mut reader = Reader::new(&bytes);
    assert!(values.iter().all(|value| reader.varint().ok() == Some(*value)));
    assert!(signed.iter().all(|value| reader.signed().ok() == Some(*value)));
    assert!(reader.is_empty() && reader.byte().is_err());
    assert!(Reader::new(&[255; 5]).varint().is_err());
}

#[test]
fn changes_rebuild_the_whole_shot() {
    let mut random = Random::new(3);
    let mut base = Shot::default();
    let mut bytes = Vec::new();
    for tick in 1..400 {
        let next = scramble(&base, &mut random, tick);
        bytes.clear();
        next.write_since(&base, &mut bytes);
        let mut read = Shot::default();
        assert!(read.read_since(tick, &base, Reader::new(&bytes)).is_ok());
        assert!(read.records().eq(next.records()));
        base = next;
    }
    bytes.clear();
    base.write_since(&base, &mut bytes);
    assert_eq!(bytes.len(), 1);
}

#[test]
fn damaged_changes_are_refused_without_harm() {
    let mut random = Random::new(9);
    let mut base = Shot::default();
    let mut bytes = Vec::new();
    for tick in 1..200 {
        let next = scramble(&base, &mut random, tick);
        bytes.clear();
        next.write_since(&base, &mut bytes);
        for _ in 0..200 {
            let mut hurt = bytes.clone();
            for _ in 0..1 + random.index(4) {
                let place = random.index(hurt.len());
                hurt[place] = random.next_u64() as u8;
            }
            hurt.truncate(random.index(hurt.len() + 1));
            let mut read = Shot::default();
            let _ = read.read_since(tick, &base, Reader::new(&hurt));
            assert!(read.records().len() <= MOST_RECORDS);
        }
        base = next;
    }
}

#[test]
fn a_hostile_player_cannot_break_the_line() {
    let mut random = Random::new(12);
    let (mut honest, mut line) = (Line::new(1, 0.0), Line::new(1, 0.0));
    let mut packet = Vec::new();
    for turn in 0..20000 {
        let now = f64::from(turn) * 0.01;
        if turn % 3 == 0 {
            let _ = honest.write_letter(&vec![1; random.index(900)]);
        }
        honest.start(now, 0, &mut packet);
        for _ in 0..random.index(5) {
            let place = random.index(packet.len());
            packet[place] = random.next_u64() as u8;
        }
        packet.truncate(9 + random.index(packet.len() - 8));
        let _ = line.accept(now, Reader::new(&packet[9..]));
        while line
            .next_letter()
            .is_some_and(|letter| letter.len() <= MOST_LETTER_BYTES)
        {}
    }
}
