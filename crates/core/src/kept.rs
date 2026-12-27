//! Icons that were fetched once are kept in a file. Windows takes tens of milliseconds for each, which for all apps
//! together makes many seconds, while reading one from here takes a fraction of one.
//!
//! The file only ever grows at its end; of two records with the same name the later one counts. Whatever a power cut
//! or anything else leaves behind in it is found by its checksum and ignored. When half of it is out of date it is written anew.
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

const MARK: u32 = 0x3149_514C;
const HEAD: usize = 24;
/// Nobody has icons larger than this.
const SIDE: u32 = 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub w: u32,
    pub h: u32,
    /// Premultiplied BGRA.
    pub bgra: Vec<u8>,
    /// When it was fetched, in days since 1970.
    pub day: u32,
}

#[derive(Clone, Copy)]
struct Place {
    /// Where the record begins, and how long its name is.
    at: u64,
    name: usize,
    /// The size that was asked for. What came may be smaller.
    px: u32,
    w: u32,
    h: u32,
    day: u32,
    sum: u32,
}
impl Place {
    fn bytes(&self) -> usize {
        self.w as usize * self.h as usize * 4
    }
    fn long(&self) -> u64 {
        (HEAD + self.name + self.bytes()) as u64
    }
}

pub struct Icons {
    file: File,
    places: HashMap<String, Place>,
    end: u64,
}

fn sum(parts: &[&[u8]]) -> u32 {
    parts.iter().flat_map(|p| p.iter()).fold(0x811c_9dc5, |h, b| (h ^ *b as u32).wrapping_mul(0x0100_0193))
}
fn head(p: &Place) -> [u8; HEAD] {
    let mut b = [0; HEAD];
    for (i, v) in [MARK, p.name as u32 | p.px << 16, p.w | p.h << 16, p.day, p.sum, 0].into_iter().enumerate() {
        b[i * 4..][..4].copy_from_slice(&v.to_le_bytes());
    }
    b
}
fn parse(b: &[u8; HEAD], at: u64) -> Option<Place> {
    let u = |i: usize| u32::from_le_bytes(b[i * 4..][..4].try_into().unwrap());
    let p = Place { at, name: (u(1) & 0xffff) as usize, px: u(1) >> 16, w: u(2) & 0xffff, h: u(2) >> 16, day: u(3), sum: u(4) };
    (u(0) == MARK && p.name > 0 && (1..=SIDE).contains(&p.w) && (1..=SIDE).contains(&p.h)).then_some(p)
}

/// What nobody has fetched again for so many days belongs to programs that are gone.
const FORGET: u32 = 60;

impl Icons {
    pub fn open(path: &Path, today: u32) -> std::io::Result<Icons> {
        let mut i = Icons::read(path)?;
        let all = i.places.len();
        i.places.retain(|_, p| today.saturating_sub(p.day) < FORGET);
        let live: u64 = i.places.values().map(Place::long).sum();
        if i.places.len() < all || i.end > 1 << 20 && live < i.end / 2 {
            let tmp = path.with_extension("tmp");
            let _ = std::fs::remove_file(&tmp);
            let mut new = Icons::read(&tmp)?;
            for (name, p) in i.places.clone() {
                if let Some(k) = i.get(&name, p.px) {
                    new.put(&name, p.px, &k)?;
                }
            }
            drop((i, new));
            std::fs::rename(&tmp, path)?;
            i = Icons::read(path)?;
        }
        Ok(i)
    }
    fn read(path: &Path) -> std::io::Result<Icons> {
        let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
        let all = file.metadata()?.len();
        let (mut r, mut at, mut places) = (BufReader::with_capacity(4096, &file), 0, HashMap::new());
        r.rewind()?;
        let mut b = [0; HEAD];
        while at + HEAD as u64 <= all && r.read_exact(&mut b).is_ok() {
            let Some(p) = parse(&b, at).filter(|p| at + p.long() <= all) else { break };
            let mut name = vec![0; p.name];
            if r.read_exact(&mut name).is_err() || r.seek_relative(p.bytes() as i64).is_err() {
                break;
            }
            let Ok(name) = String::from_utf8(name) else { break };
            places.insert(name, p);
            at += p.long();
        }
        drop(r);
        // What comes after the last whole record is written over.
        Ok(Icons { file, places, end: at })
    }
    /// The icon that was fetched under this name in this size.
    pub fn get(&mut self, name: &str, px: u32) -> Option<Kept> {
        let p = *self.places.get(name).filter(|p| p.px == px)?;
        let mut bgra = vec![0; p.bytes()];
        let ok = self.file.seek(SeekFrom::Start(p.at + (HEAD + p.name) as u64)).is_ok() && self.file.read_exact(&mut bgra).is_ok() && sum(&[name.as_bytes(), &bgra]) == p.sum;
        if !ok {
            self.places.remove(name);
            return None;
        }
        Some(Kept { w: p.w, h: p.h, bgra, day: p.day })
    }
    /// When it was fetched, if it is there in this size.
    pub fn day(&self, name: &str, px: u32) -> Option<u32> {
        self.places.get(name).filter(|p| p.px == px).map(|p| p.day)
    }
    /// All that were fetched before that day.
    pub fn older(&self, day: u32) -> Vec<String> {
        self.places.iter().filter(|p| p.1.day < day).map(|p| p.0.clone()).collect()
    }
    pub fn put(&mut self, name: &str, px: u32, k: &Kept) -> std::io::Result<()> {
        let p = Place { at: self.end, name: name.len(), px, w: k.w, h: k.h, day: k.day, sum: sum(&[name.as_bytes(), &k.bgra]) };
        if name.is_empty() || name.len() > 0xffff || px > 0xffff || !(1..=SIDE).contains(&k.w) || !(1..=SIDE).contains(&k.h) || p.bytes() != k.bgra.len() {
            return Ok(());
        }
        let mut b = Vec::with_capacity(p.long() as usize);
        b.extend(head(&p));
        b.extend(name.as_bytes());
        b.extend(&k.bgra);
        self.file.seek(SeekFrom::Start(self.end))?;
        self.file.write_all(&b)?;
        self.end += b.len() as u64;
        self.places.insert(name.into(), p);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("liquidows-kept-{name}-{}.bin", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }
    fn icon(n: u8, side: u32) -> Kept {
        Kept { w: side, h: side, bgra: vec![n; (side * side * 4) as usize], day: 20_000 + n as u32 }
    }
    #[test]
    fn what_was_kept_is_there_the_next_time() {
        let f = file("again");
        let mut i = Icons::open(&f, 20_000).unwrap();
        i.put("Żółć.App!x", 60, &icon(1, 8)).unwrap();
        i.put(r"C:\b.exe", 60, &icon(2, 5)).unwrap();
        i.put("Żółć.App!x", 60, &icon(3, 9)).unwrap();
        drop(i);
        let mut i = Icons::open(&f, 20_000).unwrap();
        assert_eq!(i.get("Żółć.App!x", 60), Some(icon(3, 9)), "the later one counts");
        assert_eq!(i.get(r"C:\b.exe", 60), Some(icon(2, 5)));
        assert_eq!((i.day(r"C:\b.exe", 60), i.day("c", 60)), (Some(20_002), None));
        assert_eq!(i.get(r"C:\b.exe", 80), None, "another size has to be fetched");
        std::fs::remove_file(f).unwrap();
    }
    #[test]
    fn a_damaged_file_loses_only_what_is_damaged() {
        let f = file("broken");
        let mut i = Icons::open(&f, 20_000).unwrap();
        for n in 1..=3 {
            i.put(&n.to_string(), 60, &icon(n, 8)).unwrap();
        }
        drop(i);
        let mut b = std::fs::read(&f).unwrap();
        let one = b.len() / 3;
        // A wrong pixel in the second, and the third cut off.
        b[one + 100] ^= 1;
        b.truncate(one * 3 - 7);
        std::fs::write(&f, &b).unwrap();
        let mut i = Icons::open(&f, 20_000).unwrap();
        assert_eq!((i.get("1", 60), i.get("2", 60), i.get("3", 60)), (Some(icon(1, 8)), None, None));
        i.put("4", 60, &icon(4, 8)).unwrap();
        drop(i);
        let mut i = Icons::open(&f, 20_000).unwrap();
        assert_eq!((i.get("1", 60), i.get("4", 60)), (Some(icon(1, 8)), Some(icon(4, 8))));
        drop(i);
        for junk in [&b"not icons at all, just some words"[..], &[0xff; 5000], &[]] {
            std::fs::write(&f, junk).unwrap();
            let mut i = Icons::open(&f, 20_000).unwrap();
            assert_eq!(i.get("1", 60), None);
            i.put("1", 60, &icon(1, 8)).unwrap();
            assert_eq!(i.get("1", 60), Some(icon(1, 8)));
        }
        std::fs::remove_file(f).unwrap();
    }
    #[test]
    fn programs_that_are_gone_are_forgotten() {
        let f = file("gone");
        let mut i = Icons::open(&f, 20_001).unwrap();
        i.put("old", 60, &icon(1, 8)).unwrap();
        i.put("new", 60, &icon(50, 8)).unwrap();
        assert_eq!(i.older(20_010), ["old"]);
        drop(i);
        let mut i = Icons::open(&f, 20_065).unwrap();
        assert_eq!((i.get("old", 60), i.get("new", 60)), (None, Some(icon(50, 8))));
        drop(i);
        assert_eq!(std::fs::metadata(&f).unwrap().len(), (HEAD + 3 + 8 * 8 * 4) as u64);
        std::fs::remove_file(f).unwrap();
    }
    #[test]
    fn it_does_not_grow_for_ever() {
        let f = file("grows");
        let mut i = Icons::open(&f, 20_000).unwrap();
        for n in 0..120 {
            i.put("a", 60, &icon(n, 60)).unwrap();
            i.put("b", 60, &icon(7, 60)).unwrap();
        }
        drop(i);
        let before = std::fs::metadata(&f).unwrap().len();
        let mut i = Icons::open(&f, 20_000).unwrap();
        assert!(before > 3_000_000 && std::fs::metadata(&f).unwrap().len() < 40_000);
        assert_eq!((i.get("a", 60), i.get("b", 60)), (Some(icon(119, 60)), Some(icon(7, 60))));
        drop(i);
        std::fs::remove_file(f).unwrap();
    }
}
