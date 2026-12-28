// SPDX-License-Identifier: Apache-2.0

//! Who a Sendspin server or player is paired with, and the secrets that
//! prove it. Kept in a file that only its owner can read.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use super::proto;

/// Most pairings kept. The specification asks a player for at least 5, and
/// for more than it has connections open.
const MAX_RECORDS: usize = 32;

/// One pairing.
#[derive(Clone, PartialEq, Eq)]
pub struct Record {
    /// The other side's id: its public key.
    pub id: String,
    /// What it called itself when it was paired.
    pub name: String,
    pub psk: [u8; 32],
}

impl std::fmt::Debug for Record {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Record({} {:?})", self.id, self.name)
    }
}

#[derive(Serialize, Deserialize)]
struct SavedRecord {
    id: String,
    name: String,
    psk: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    /// A player's own pairing key, which its token carries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pairing_psk: Option<String>,
    #[serde(default)]
    paired: Vec<SavedRecord>,
}

#[derive(Clone, Default)]
struct Inner {
    pairing_psk: Option<[u8; 32]>,
    /// The one used last first.
    records: Vec<Record>,
}

/// The pairings of one server or player.
#[derive(Default)]
pub struct TrustStore {
    path: Option<PathBuf>,
    inner: Mutex<Inner>,
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

impl Inner {
    fn load(path: &Path) -> io::Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let saved: Saved =
            serde_json::from_str(&text).map_err(|_| invalid("not a pairing file"))?;
        let key = |s: &str| proto::key_from_b64url(s).ok_or_else(|| invalid("a bad key in it"));
        Ok(Self {
            pairing_psk: saved.pairing_psk.as_deref().map(key).transpose()?,
            records: saved
                .paired
                .into_iter()
                .map(|r| {
                    key(&r.id)?;
                    Ok(Record {
                        psk: key(&r.psk)?,
                        id: r.id,
                        name: r.name,
                    })
                })
                .collect::<io::Result<_>>()?,
        })
    }

    /// Written whole to a new file, which then takes the old one's place.
    fn save(&self, path: &Path) -> io::Result<()> {
        let saved = Saved {
            pairing_psk: self.pairing_psk.map(|k| proto::b64url(&k)),
            paired: self
                .records
                .iter()
                .map(|r| SavedRecord {
                    id: r.id.clone(),
                    name: r.name.clone(),
                    psk: proto::b64url(&r.psk),
                })
                .collect(),
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let new = path.with_extension("new");
        // One left by a crash may have other permissions.
        match std::fs::remove_file(&new) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let mut f = super::private_file(&new)?;
        f.write_all(serde_json::to_string_pretty(&saved)?.as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&new, path)
    }
}

impl TrustStore {
    /// The pairings kept in `path`, none if there is no such file; without
    /// a path, they are forgotten with the process.
    pub fn open(path: Option<PathBuf>) -> io::Result<Self> {
        let inner = path.as_deref().map(Inner::load).transpose()?;
        Ok(Self {
            path,
            inner: Mutex::new(inner.unwrap_or_default()),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Make a change, if it can be saved.
    fn change<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> io::Result<T> {
        let mut inner = self.lock();
        let mut new = inner.clone();
        let out = f(&mut new);
        if let Some(path) = &self.path {
            new.save(path)?;
        }
        *inner = new;
        Ok(out)
    }

    /// The player's own pairing key, made on first use.
    pub fn pairing_psk(&self) -> io::Result<[u8; 32]> {
        if let Some(k) = self.lock().pairing_psk {
            return Ok(k);
        }
        self.change(|i| *i.pairing_psk.get_or_insert_with(rand::random))
    }

    pub fn records(&self) -> Vec<Record> {
        self.lock().records.clone()
    }

    pub fn get(&self, id: &str) -> Option<Record> {
        self.lock().records.iter().find(|r| r.id == id).cloned()
    }

    /// The pairing whose key has this `psk_id`. It counts as used.
    pub fn find(&self, psk_id: &str) -> Option<Record> {
        let mut inner = self.lock();
        let i = inner
            .records
            .iter()
            .position(|r| proto::psk_id(&r.psk) == psk_id)?;
        inner.records[..=i].rotate_right(1);
        Some(inner.records[0].clone())
    }

    /// Keep a new pairing, in place of an older one with the same id. When
    /// there are too many, the one not used for longest goes, but none of
    /// `connected`.
    pub fn put(&self, record: Record, connected: &[String]) -> io::Result<()> {
        self.change(|i| {
            i.records.retain(|r| r.id != record.id);
            while i.records.len() >= MAX_RECORDS {
                let Some(old) = i.records.iter().rposition(|r| !connected.contains(&r.id)) else {
                    break;
                };
                i.records.remove(old);
            }
            i.records.insert(0, record);
        })
    }

    /// Forget the pairing with `id`. Whether there was one.
    pub fn remove(&self, id: &str) -> io::Result<bool> {
        if self.get(id).is_none() {
            return Ok(false);
        }
        self.change(|i| i.records.retain(|r| r.id != id))?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(n: u8) -> Record {
        Record {
            id: proto::b64url(&[n; 32]),
            name: format!("Server {n}"),
            psk: [n ^ 0x55; 32],
        }
    }

    #[test]
    fn test_pairings_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("sendspin-pairings");
        let store = TrustStore::open(Some(path.clone())).unwrap();
        assert!(store.records().is_empty());
        let psk = store.pairing_psk().unwrap();
        store.put(record(1), &[]).unwrap();
        store.put(record(2), &[]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        let again = TrustStore::open(Some(path.clone())).unwrap();
        assert_eq!(again.pairing_psk().unwrap(), psk);
        assert_eq!(again.records(), [record(2), record(1)]);
        // Pairing again replaces the key.
        let new = Record {
            psk: [9; 32],
            ..record(1)
        };
        again.put(new.clone(), &[]).unwrap();
        assert_eq!(again.get(&new.id), Some(new.clone()));
        assert_eq!(again.records().len(), 2);
        assert!(again.remove(&new.id).unwrap());
        assert!(!again.remove(&new.id).unwrap());
        assert_eq!(
            TrustStore::open(Some(path.clone())).unwrap().records(),
            [record(2)]
        );

        std::fs::write(&path, "{\"paired\": [{}]}").unwrap();
        assert!(TrustStore::open(Some(path)).is_err());
    }

    #[test]
    fn test_the_one_not_used_for_longest_makes_room() {
        let store = TrustStore::default();
        for n in 0..MAX_RECORDS as u8 {
            store.put(record(n), &[]).unwrap();
        }
        let used = store.find(&proto::psk_id(&record(0).psk)).unwrap();
        assert_eq!(used, record(0));
        assert!(store.find(proto::SENTINEL_PSK_ID).is_none());
        // 1 is the oldest now, but it is connected.
        store.put(record(200), &[record(1).id]).unwrap();
        assert_eq!(store.records().len(), MAX_RECORDS);
        assert!(store.get(&record(0).id).is_some());
        assert!(store.get(&record(1).id).is_some());
        assert!(store.get(&record(2).id).is_none());
    }

    #[test]
    fn test_what_cannot_be_saved_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = TrustStore::open(Some(dir.path().join("file").join("x"))).unwrap();
        std::fs::write(dir.path().join("file"), "").unwrap();
        assert!(store.put(record(1), &[]).is_err());
        assert!(store.records().is_empty());
    }
}
