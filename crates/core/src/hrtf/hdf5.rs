// SPDX-License-Identifier: Apache-2.0

//! The part of HDF5 that SOFA files use, read only.
//!
//! Written from the *HDF5 File Format Specification Version 3.0* (The HDF
//! Group). It knows what the netCDF-4 library and the usual SOFA tools write:
//! one root group, arrays of numbers that are contiguous, compact or in
//! chunks (version 1 B-tree, or a single chunk), deflate, shuffle and
//! Fletcher-32 filters, and text attributes. Anything else is refused by name.
//!
//! A file may come from a stranger, so nothing in it is believed: every
//! address and length is checked against the bytes there are, sizes are
//! limited before memory is taken, and the work is counted, so a file that
//! points at itself ends. It never needs more than the file, the array asked
//! for and one chunk in memory.

use std::cell::Cell;
use std::collections::{BTreeMap, HashSet};
use std::io::Read;

use flate2::read::ZlibDecoder;

/// Why a file can't be read, in words for a person.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Hdf5Error {
    #[error("this isn't an HDF5 file, which every SOFA file is")]
    NotHdf5,
    #[error("the file is damaged or cut off ({0})")]
    Damaged(&'static str),
    #[error("the file uses a part of HDF5 that Audio Ninja can't read: {0}")]
    Unsupported(&'static str),
    #[error("the file is too large to use ({0})")]
    TooLarge(&'static str),
}

use Hdf5Error::{Damaged, NotHdf5, TooLarge, Unsupported};

type Result<T> = std::result::Result<T, Hdf5Error>;

const SIGNATURE: &[u8; 8] = b"\x89HDF\r\n\x1a\n";
/// "There is nothing" as an address.
const UNDEFINED: u64 = u64::MAX;
/// Most numbers in one array.
const MAX_VALUES: usize = 32 << 20;
/// Most bytes of one chunk, unpacked.
const MAX_CHUNK: usize = 64 << 20;
/// Most structures (headers, tree nodes, messages, ...) one file may make us
/// look at. Real files have a few thousand.
const MAX_STEPS: usize = 200_000;
/// Most bytes unpacked for one array: this, or this many times its own size.
const MAX_UNPACKED: (usize, usize) = (256 << 20, 4);

/// Reads forward through a slice; past its end is an error.
#[derive(Clone, Copy)]
struct Cursor<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    fn left(&self) -> usize {
        self.data.len() - self.at
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.data.len());
        let end = end.ok_or(Damaged("something ends too early"))?;
        let part = &self.data[self.at..end];
        self.at = end;
        Ok(part)
    }

    fn skip(&mut self, n: usize) -> Result<()> {
        self.take(n).map(|_| ())
    }

    /// A little-endian number of `n` bytes, at most 8.
    fn uint(&mut self, n: usize) -> Result<u64> {
        debug_assert!(n <= 8);
        let bytes = self.take(n)?;
        Ok(bytes.iter().rev().fold(0, |v, b| v << 8 | u64::from(*b)))
    }

    /// As [`Self::uint`], with all bits set meaning nothing.
    fn address(&mut self, n: usize) -> Result<u64> {
        let v = self.uint(n)?;
        Ok(if v == u64::MAX >> (64 - 8 * n) {
            UNDEFINED
        } else {
            v
        })
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16> {
        Ok(self.uint(2)? as u16)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(self.uint(4)? as u32)
    }

    fn expect(&mut self, signature: &[u8; 4], what: &'static str) -> Result<()> {
        if self.take(4)? == signature {
            Ok(())
        } else {
            Err(Damaged(what))
        }
    }
}

fn size(v: u64) -> Result<usize> {
    usize::try_from(v).map_err(|_| Damaged("a length is impossible"))
}

/// What a number is stored as.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    F32,
    F64,
    Int { signed: bool },
}

#[derive(Clone, Copy, Debug)]
struct NumberType {
    kind: Kind,
    bytes: usize,
    big_endian: bool,
}

/// The type of an attribute or array.
#[derive(Clone, Copy, Debug)]
enum Type {
    Number(NumberType),
    Text {
        bytes: usize,
    },
    /// Text somewhere else in the file.
    FarText,
    Other,
}

impl Type {
    fn parse(data: &[u8]) -> Result<Self> {
        let mut c = Cursor::new(data);
        let class = c.u8()? & 0x0f;
        let bits = c.u8()?;
        c.skip(2)?;
        let bytes = c.u32()? as usize;
        let number = |kind| {
            Self::Number(NumberType {
                kind,
                bytes,
                big_endian: bits & 1 != 0,
            })
        };
        Ok(match (class, bytes) {
            (0, 1 | 2 | 4 | 8) => number(Kind::Int {
                signed: bits & 8 != 0,
            }),
            // IEEE: the sign on top, the mantissa below the exponent. Nobody
            // writes another float into a SOFA file.
            (1, 4) if bits & 0x40 == 0 => number(Kind::F32),
            (1, 8) if bits & 0x40 == 0 => number(Kind::F64),
            (3, _) => Self::Text { bytes },
            (9, 16) if bits & 0x0f == 1 => Self::FarText,
            _ => Self::Other,
        })
    }
}

impl NumberType {
    fn read(self, raw: &[u8]) -> f64 {
        let mut b = [0u8; 8];
        b[..self.bytes].copy_from_slice(&raw[..self.bytes]);
        if self.big_endian {
            b[..self.bytes].reverse();
        }
        let v = u64::from_le_bytes(b);
        match self.kind {
            Kind::F32 => f64::from(f32::from_bits(v as u32)),
            Kind::F64 => f64::from_bits(v),
            Kind::Int { signed: false } => v as f64,
            Kind::Int { signed: true } => {
                let shift = 64 - 8 * self.bytes as u32;
                ((v << shift) as i64 >> shift) as f64
            }
        }
    }
}

/// The lengths of an array; none for a single value.
fn dataspace(data: &[u8], length_bytes: usize) -> Result<Vec<usize>> {
    let mut c = Cursor::new(data);
    let version = c.u8()?;
    let rank = usize::from(c.u8()?);
    match version {
        1 => c.skip(6)?,
        2 => {
            c.skip(1)?;
            if c.u8()? == 2 {
                return Ok(vec![0]); // no values at all
            }
        }
        _ => return Err(Unsupported("an unknown kind of array")),
    }
    if rank > 8 {
        return Err(Unsupported("an array with more than 8 dimensions"));
    }
    (0..rank).map(|_| size(c.uint(length_bytes)?)).collect()
}

fn count(dims: &[usize]) -> Result<usize> {
    let n = dims.iter().try_fold(1usize, |n, d| n.checked_mul(*d));
    n.filter(|n| *n <= MAX_VALUES)
        .ok_or(TooLarge("an array in it has too many values"))
}

#[derive(Clone, Debug)]
enum Layout<'a> {
    Compact(&'a [u8]),
    Contiguous {
        at: u64,
        bytes: u64,
    },
    /// Chunks found through a B-tree.
    Chunked {
        tree: u64,
        chunk: Vec<usize>,
    },
    /// All in one chunk.
    OneChunk {
        at: u64,
        /// Packed size, if it went through filters.
        packed: Option<u64>,
    },
}

/// One step of undoing what the writer did to a chunk.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Filter {
    Deflate,
    Shuffle { bytes: usize },
    Fletcher32,
}

fn filters(data: &[u8], element: usize) -> Result<Vec<Filter>> {
    let mut c = Cursor::new(data);
    let version = c.u8()?;
    let n = c.u8()?;
    match version {
        1 => c.skip(6)?,
        2 => {}
        _ => return Err(Unsupported("an unknown list of filters")),
    }
    let mut list = Vec::new();
    for _ in 0..n {
        let id = c.u16()?;
        let name = if version == 1 || id >= 256 {
            usize::from(c.u16()?)
        } else {
            0
        };
        c.skip(2)?;
        let values = usize::from(c.u16()?);
        c.skip(if version == 1 {
            name.next_multiple_of(8)
        } else {
            name
        })?;
        let first = (values > 0).then(|| c.u32()).transpose()?;
        c.skip(4 * values.saturating_sub(1))?;
        if version == 1 && values % 2 == 1 {
            c.skip(4)?;
        }
        list.push(match id {
            1 => Filter::Deflate,
            2 => Filter::Shuffle {
                bytes: first.map_or(element, |b| b as usize),
            },
            3 => Filter::Fletcher32,
            _ => return Err(Unsupported("a compression other than deflate")),
        });
    }
    if list.len() > 4 {
        return Err(Unsupported("more than 4 filters on one array"));
    }
    Ok(list)
}

/// One message of an object's header.
struct Message<'a> {
    kind: u16,
    data: &'a [u8],
}

/// An attribute's value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Numbers(Vec<f64>),
}

/// An array as it is described in the file.
#[derive(Clone, Debug)]
pub struct Dataset<'a> {
    dims: Vec<usize>,
    number: Option<NumberType>,
    layout: Layout<'a>,
    filters: Vec<Filter>,
    attributes: BTreeMap<String, Value>,
}

impl Dataset<'_> {
    /// Its lengths, the slowest dimension first.
    pub fn dims(&self) -> &[usize] {
        &self.dims
    }

    /// A text attribute.
    pub fn text(&self, name: &str) -> Option<&str> {
        match self.attributes.get(name) {
            Some(Value::Text(t)) => Some(t),
            _ => None,
        }
    }
}

/// An open file.
pub struct Hdf5File<'a> {
    /// From the signature on: addresses count from there.
    data: &'a [u8],
    offset_bytes: usize,
    length_bytes: usize,
    attributes: BTreeMap<String, Value>,
    /// The arrays, and where their headers are.
    members: BTreeMap<String, u64>,
    steps: Cell<usize>,
}

impl<'a> Hdf5File<'a> {
    /// Read the names of what is in the file, and its attributes.
    pub fn open(file: &'a [u8]) -> Result<Self> {
        // At the start, or after a block that isn't HDF5's, of 512, 1024, ...
        let start = std::iter::once(0)
            .chain((9..20).map(|p| 1usize << p))
            .find(|s| file.get(*s..s + 8).is_some_and(|b| b == SIGNATURE))
            .ok_or(NotHdf5)?;
        let data = &file[start..];
        let mut c = Cursor::new(data);
        c.skip(8)?;
        let version = c.u8()?;
        let (offset_bytes, length_bytes);
        let root = match version {
            0 | 1 => {
                c.skip(4)?;
                offset_bytes = usize::from(c.u8()?);
                length_bytes = usize::from(c.u8()?);
                check_sizes(offset_bytes, length_bytes)?;
                // Group sizes and flags; then the base, free space, end and
                // driver addresses, and the name of the root.
                c.skip(if version == 0 { 9 } else { 13 })?;
                c.skip(5 * offset_bytes)?;
                c.address(offset_bytes)?
            }
            2 | 3 => {
                offset_bytes = usize::from(c.u8()?);
                length_bytes = usize::from(c.u8()?);
                check_sizes(offset_bytes, length_bytes)?;
                c.skip(1 + 3 * offset_bytes)?;
                c.address(offset_bytes)?
            }
            _ => return Err(Unsupported("a newer version of the format")),
        };
        let mut file = Self {
            data,
            offset_bytes,
            length_bytes,
            attributes: BTreeMap::new(),
            members: BTreeMap::new(),
            steps: Cell::new(0),
        };
        let messages = file.messages(root)?;
        file.attributes = file.attributes(&messages);
        file.members = file.members(&messages)?;
        Ok(file)
    }

    /// A text attribute of the whole file.
    pub fn text(&self, name: &str) -> Option<&str> {
        match self.attributes.get(name) {
            Some(Value::Text(t)) => Some(t),
            _ => None,
        }
    }

    /// The array of this name, if there is one.
    pub fn dataset(&self, name: &str) -> Result<Option<Dataset<'a>>> {
        let Some(address) = self.members.get(name) else {
            return Ok(None);
        };
        self.dataset_at(*address).map(Some)
    }

    /// Count work, and stop when a file makes too much of it.
    fn step(&self) -> Result<()> {
        let n = self.steps.get() + 1;
        self.steps.set(n);
        if n > MAX_STEPS {
            return Err(Damaged("it has no end"));
        }
        Ok(())
    }

    fn at(&self, address: u64) -> Result<Cursor<'a>> {
        self.step()?;
        let from = size(address)?;
        let data = self.data.get(from..);
        Ok(Cursor::new(
            data.ok_or(Damaged("something is past the end of the file"))?,
        ))
    }

    fn block(&self, address: u64, bytes: u64) -> Result<&'a [u8]> {
        self.at(address)?.take(size(bytes)?)
    }

    /// The messages in the header of the object at `address`.
    fn messages(&self, address: u64) -> Result<Vec<Message<'a>>> {
        let mut c = self.at(address)?;
        let mut messages = Vec::new();
        // Parts of the header still to read.
        let mut parts: Vec<&'a [u8]> = Vec::new();
        let v2 = c.data.starts_with(b"OHDR");
        let mut tracked = false;
        if v2 {
            c.skip(4)?;
            if c.u8()? != 2 {
                return Err(Unsupported("a newer kind of object"));
            }
            let flags = c.u8()?;
            tracked = flags & 0x04 != 0;
            c.skip(if flags & 0x20 != 0 { 16 } else { 0 })?;
            c.skip(if flags & 0x10 != 0 { 4 } else { 0 })?;
            let bytes = c.uint(1 << (flags & 3))?;
            parts.push(c.take(size(bytes)?)?);
        } else {
            if c.u8()? != 1 {
                return Err(Damaged("an object has no header"));
            }
            c.skip(7)?;
            let bytes = c.u32()?;
            c.skip(4)?;
            parts.push(c.take(bytes as usize)?);
        }
        while let Some(part) = parts.pop() {
            let mut c = Cursor::new(part);
            let head = match (v2, tracked) {
                (false, _) => 8,
                (true, false) => 4,
                (true, true) => 6,
            };
            while c.left() >= head {
                self.step()?;
                let (kind, bytes, flags);
                if v2 {
                    kind = u16::from(c.u8()?);
                    bytes = c.u16()?;
                    flags = c.u8()?;
                    c.skip(if tracked { 2 } else { 0 })?;
                } else {
                    kind = c.u16()?;
                    bytes = c.u16()?;
                    flags = c.u8()?;
                    c.skip(3)?;
                }
                let data = c.take(usize::from(bytes))?;
                if kind == 0x10 {
                    let mut m = Cursor::new(data);
                    let at = m.address(self.offset_bytes)?;
                    let bytes = m.uint(self.length_bytes)?;
                    let mut block = self.block(at, bytes)?;
                    if v2 {
                        // Its signature, and its checksum at the end.
                        let inner = block.len().checked_sub(4).filter(|n| *n >= 4);
                        let inner = inner.ok_or(Damaged("a header goes on too short"))?;
                        Cursor::new(block).expect(b"OCHK", "a header goes on nowhere")?;
                        block = &block[4..inner];
                    }
                    parts.push(block);
                } else if flags & 2 != 0 && matches!(kind, 0x01 | 0x03 | 0x08 | 0x0b) {
                    return Err(Unsupported("a shared description"));
                } else {
                    messages.push(Message { kind, data });
                }
            }
        }
        Ok(messages)
    }

    /// The names in the root group, and where each object is.
    fn members(&self, messages: &[Message<'a>]) -> Result<BTreeMap<String, u64>> {
        let mut members = BTreeMap::new();
        for m in messages {
            let mut c = Cursor::new(m.data);
            match m.kind {
                0x11 => {
                    let tree = c.address(self.offset_bytes)?;
                    let heap = c.address(self.offset_bytes)?;
                    self.old_group(tree, heap, &mut members)?;
                }
                0x06 => self.link(m.data, &mut members)?,
                0x02 => {
                    c.skip(1)?;
                    let flags = c.u8()?;
                    c.skip(if flags & 1 != 0 { 8 } else { 0 })?;
                    let heap = c.address(self.offset_bytes)?;
                    let tree = c.address(self.offset_bytes)?;
                    for link in self.dense(heap, tree, 5)? {
                        self.link(link, &mut members)?;
                    }
                }
                _ => {}
            }
        }
        Ok(members)
    }

    /// A link in the newer style of groups. Only hard links matter.
    fn link(&self, data: &[u8], members: &mut BTreeMap<String, u64>) -> Result<()> {
        let mut c = Cursor::new(data);
        c.skip(1)?;
        let flags = c.u8()?;
        let kind = if flags & 0x08 != 0 { c.u8()? } else { 0 };
        c.skip(if flags & 0x04 != 0 { 8 } else { 0 })?;
        c.skip(if flags & 0x10 != 0 { 1 } else { 0 })?;
        let length = c.uint(1 << (flags & 3))?;
        let name = text(c.take(size(length)?)?);
        if kind == 0 {
            members.insert(name, c.address(self.offset_bytes)?);
        }
        Ok(())
    }

    /// A group in the older style: a B-tree of symbol tables, and a heap with
    /// the names.
    fn old_group(&self, tree: u64, heap: u64, members: &mut BTreeMap<String, u64>) -> Result<()> {
        let mut h = self.at(heap)?;
        h.expect(b"HEAP", "the names of a group are missing")?;
        h.skip(4)?;
        let bytes = h.uint(self.length_bytes)?;
        h.skip(self.length_bytes)?;
        let names = self.block(h.address(self.offset_bytes)?, bytes)?;
        for table in self.tree_leaves(tree, 0, self.length_bytes)? {
            let mut c = self.at(table.child)?;
            c.expect(b"SNOD", "a list of names is missing")?;
            c.skip(2)?;
            for _ in 0..c.u16()? {
                self.step()?;
                let name = size(c.uint(self.offset_bytes)?)?;
                let object = c.address(self.offset_bytes)?;
                c.skip(24)?;
                let name = names.get(name..).ok_or(Damaged("a name is missing"))?;
                let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
                members.insert(text(&name[..end]), object);
            }
        }
        Ok(())
    }

    /// The lowest entries of a version 1 B-tree of `kind`, whose keys have
    /// `key` bytes.
    fn tree_leaves(&self, root: u64, kind: u8, key: usize) -> Result<Vec<Leaf<'a>>> {
        let mut leaves = Vec::new();
        if root == UNDEFINED {
            return Ok(leaves);
        }
        let mut seen = HashSet::new();
        let mut nodes = vec![root];
        while let Some(at) = nodes.pop() {
            if !seen.insert(at) {
                return Err(Damaged("a tree in it points at itself"));
            }
            let mut c = self.at(at)?;
            c.expect(b"TREE", "a part of an array is missing")?;
            if c.u8()? != kind {
                return Err(Damaged("a tree is of the wrong kind"));
            }
            let level = c.u8()?;
            let entries = c.u16()?;
            c.skip(2 * self.offset_bytes)?;
            for _ in 0..entries {
                self.step()?;
                let key = c.take(key)?;
                let child = c.address(self.offset_bytes)?;
                if level == 0 {
                    leaves.push(Leaf { key, child });
                } else {
                    nodes.push(child);
                }
            }
        }
        Ok(leaves)
    }

    /// The objects in a fractal heap that a version 2 B-tree of `kind` lists:
    /// 5 for the links of a group, 8 for the attributes of an object.
    fn dense(&self, heap: u64, tree: u64, kind: u8) -> Result<Vec<&'a [u8]>> {
        if heap == UNDEFINED || tree == UNDEFINED {
            return Ok(Vec::new());
        }
        let heap = Heap::open(self, heap)?;
        let mut c = self.at(tree)?;
        c.expect(b"BTHD", "an index is missing")?;
        c.skip(1)?;
        if c.u8()? != kind {
            return Err(Damaged("an index is of the wrong kind"));
        }
        let node_bytes = c.u32()? as usize;
        let record = usize::from(c.u16()?);
        let depth = c.u16()?;
        c.skip(2)?;
        let root = c.address(self.offset_bytes)?;
        let in_root = usize::from(c.u16()?);
        // Where the heap's own id of an object is in a record.
        let id = match kind {
            5 => 4..record,
            _ => 0..heap.id_bytes,
        };
        if record == 0 || id.start >= record || id.end > record || record + 10 > node_bytes {
            return Err(Damaged("an index makes no sense"));
        }
        let most = (node_bytes - 10) / record;
        let mut objects = Vec::new();
        let mut read = |c: &mut Cursor<'a>| -> Result<()> {
            self.step()?;
            objects.push(heap.object(self, &c.take(record)?[id.clone()])?);
            Ok(())
        };
        if root == UNDEFINED || in_root == 0 {
            return Ok(objects);
        }
        let mut leaves = Vec::new();
        match depth {
            0 => leaves.push((root, in_root)),
            1 => {
                let mut c = self.at(root)?;
                c.expect(b"BTIN", "an index is missing")?;
                c.skip(2)?;
                for _ in 0..in_root {
                    read(&mut c)?;
                }
                let counter = bytes_for(most as u64);
                for _ in 0..=in_root {
                    let at = c.address(self.offset_bytes)?;
                    leaves.push((at, size(c.uint(counter)?)?));
                }
            }
            _ => return Err(Unsupported("an index of thousands of names")),
        }
        for (at, records) in leaves {
            let mut c = self.at(at)?;
            c.expect(b"BTLF", "an index is missing")?;
            c.skip(2)?;
            for _ in 0..records {
                read(&mut c)?;
            }
        }
        Ok(objects)
    }

    /// The attributes of an object. One that can't be read is left out: they
    /// only describe.
    fn attributes(&self, messages: &[Message<'a>]) -> BTreeMap<String, Value> {
        let mut raw: Vec<&'a [u8]> = Vec::new();
        for m in messages {
            match m.kind {
                0x0c => raw.push(m.data),
                0x15 => {
                    let list = || {
                        let mut c = Cursor::new(m.data);
                        c.skip(1)?;
                        let flags = c.u8()?;
                        c.skip(if flags & 1 != 0 { 2 } else { 0 })?;
                        let heap = c.address(self.offset_bytes)?;
                        let tree = c.address(self.offset_bytes)?;
                        self.dense(heap, tree, 8)
                    };
                    raw.extend(list().unwrap_or_default());
                }
                _ => {}
            }
        }
        raw.iter()
            .filter_map(|data| self.attribute(data).ok().flatten())
            .collect()
    }

    fn attribute(&self, data: &[u8]) -> Result<Option<(String, Value)>> {
        let mut c = Cursor::new(data);
        let version = c.u8()?;
        let flags = c.u8()?;
        let name = usize::from(c.u16()?);
        let kind = usize::from(c.u16()?);
        let space = usize::from(c.u16()?);
        let pad = |n: usize| {
            if version == 1 {
                n.next_multiple_of(8)
            } else {
                n
            }
        };
        match version {
            1 => {}
            2 | 3 if flags == 0 => c.skip(usize::from(version == 3))?,
            _ => return Ok(None),
        }
        let name = text(c.take(pad(name))?);
        let kind = Type::parse(c.take(pad(kind))?)?;
        let n = count(&dataspace(c.take(pad(space))?, self.length_bytes)?)?;
        let value = match kind {
            Type::Text { bytes } => {
                let whole = bytes.checked_mul(n).filter(|b| *b <= c.left());
                Value::Text(text(c.take(whole.ok_or(Damaged("a text is cut off"))?)?))
            }
            Type::FarText if n == 1 => Value::Text(self.far_text(&mut c)?),
            Type::Number(t) if n <= 16 => {
                let raw = c.take(n * t.bytes)?;
                Value::Numbers(raw.chunks_exact(t.bytes).map(|b| t.read(b)).collect())
            }
            _ => return Ok(None),
        };
        Ok(Some((name, value)))
    }

    /// Text in the file's global heap.
    fn far_text(&self, c: &mut Cursor<'_>) -> Result<String> {
        let length = c.u32()? as usize;
        let at = c.address(self.offset_bytes)?;
        let index = c.u32()?;
        let mut h = self.at(at)?;
        h.expect(b"GCOL", "a text is missing")?;
        h.skip(4)?;
        let bytes = h.uint(self.length_bytes)?;
        let mut h = Cursor::new(self.block(at, bytes)?);
        h.skip(8 + self.length_bytes)?;
        while h.left() >= 8 + self.length_bytes {
            self.step()?;
            let id = h.u16()?;
            h.skip(6)?;
            let bytes = size(h.uint(self.length_bytes)?)?;
            if id == 0 {
                break; // the space that is left
            }
            let object = h.take(bytes)?;
            if u32::from(id) == index {
                return Ok(text(&object[..length.min(bytes)]));
            }
            h.skip(bytes.next_multiple_of(8) - bytes)?;
        }
        Err(Damaged("a text is missing"))
    }

    /// The array at the address of a member.
    fn dataset_at(&self, address: u64) -> Result<Dataset<'a>> {
        let messages = self.messages(address)?;
        let find = |kind| messages.iter().find(|m| m.kind == kind).map(|m| m.data);
        let missing = Damaged("an array has no description");
        let dims = dataspace(find(0x01).ok_or(missing.clone())?, self.length_bytes)?;
        let number = match Type::parse(find(0x03).ok_or(missing.clone())?)? {
            Type::Number(t) => Some(t),
            _ => None,
        };
        let element = number.map_or(1, |t| t.bytes);
        Ok(Dataset {
            layout: self.layout(find(0x08).ok_or(missing)?, dims.len())?,
            filters: find(0x0b).map_or(Ok(Vec::new()), |d| filters(d, element))?,
            attributes: self.attributes(&messages),
            dims,
            number,
        })
    }

    fn layout(&self, data: &'a [u8], rank: usize) -> Result<Layout<'a>> {
        let mut c = Cursor::new(data);
        let version = c.u8()?;
        let class = c.u8()?;
        Ok(match (version, class) {
            (3 | 4, 0) => {
                let bytes = usize::from(c.u16()?);
                Layout::Compact(c.take(bytes)?)
            }
            (3 | 4, 1) => Layout::Contiguous {
                at: c.address(self.offset_bytes)?,
                bytes: c.uint(self.length_bytes)?,
            },
            (3, 2) => {
                // One more than the array has: the bytes of a value.
                if usize::from(c.u8()?) != rank + 1 {
                    return Err(Damaged("the parts of an array don't fit it"));
                }
                let tree = c.address(self.offset_bytes)?;
                let chunk: Result<_> = (0..rank).map(|_| Ok(c.u32()? as usize)).collect();
                Layout::Chunked {
                    tree,
                    chunk: chunk?,
                }
            }
            (4, 2) => {
                let flags = c.u8()?;
                let dims = usize::from(c.u8()?);
                let each = usize::from(c.u8()?);
                c.skip(dims.saturating_mul(each))?;
                if c.u8()? != 1 {
                    return Err(Unsupported("a newer way to divide arrays"));
                }
                let packed = if flags & 2 != 0 {
                    let bytes = c.uint(self.length_bytes)?;
                    c.skip(4)?;
                    Some(bytes)
                } else {
                    None
                };
                Layout::OneChunk {
                    at: c.address(self.offset_bytes)?,
                    packed,
                }
            }
            _ => return Err(Unsupported("an old or new way to store arrays")),
        })
    }

    /// The values of `d`, in the order of its dimensions.
    pub fn numbers(&self, d: &Dataset<'a>) -> Result<Vec<f32>> {
        let number = d.number.ok_or(Unsupported("values that aren't numbers"))?;
        let n = count(&d.dims)?;
        let bytes = n * number.bytes;
        let convert = |raw: &[u8]| -> Vec<f32> {
            raw.chunks_exact(number.bytes)
                .map(|b| number.read(b) as f32)
                .collect()
        };
        let enough = |raw: &'a [u8]| raw.get(..bytes).ok_or(Damaged("an array is cut off"));
        match &d.layout {
            _ if n == 0 => Ok(Vec::new()),
            Layout::Compact(raw) => Ok(convert(enough(raw)?)),
            // Never written: all zero.
            Layout::Contiguous { at, .. } | Layout::OneChunk { at, .. } if *at == UNDEFINED => {
                Ok(vec![0.0; n])
            }
            Layout::Contiguous { at, bytes } => Ok(convert(enough(self.block(*at, *bytes)?)?)),
            Layout::OneChunk { at, packed } => {
                let raw = self.block(*at, packed.unwrap_or(bytes as u64))?;
                let raw = unpack(raw, &d.filters, 0, bytes)?;
                Ok(convert(&raw))
            }
            Layout::Chunked { tree, chunk } => self.chunks(d, number, *tree, chunk, n),
        }
    }

    fn chunks(
        &self,
        d: &Dataset<'a>,
        number: NumberType,
        tree: u64,
        chunk: &[usize],
        n: usize,
    ) -> Result<Vec<f32>> {
        let bytes = chunk
            .iter()
            .try_fold(number.bytes, |b, d| b.checked_mul(*d))
            .filter(|b| *b > 0 && *b <= MAX_CHUNK)
            .ok_or(TooLarge("one part of an array in it is huge"))?;
        let rank = d.dims.len();
        let mut values = vec![0.0f32; n];
        let mut work = 0usize;
        for leaf in self.tree_leaves(tree, 1, 8 + 8 * (rank + 1))? {
            work = work.saturating_add(bytes);
            if work > MAX_UNPACKED.0.max(MAX_UNPACKED.1 * n * number.bytes) {
                return Err(Damaged("an array has too many parts"));
            }
            let mut key = Cursor::new(leaf.key);
            let packed = key.u32()?;
            let skipped = key.u32()?;
            let start: Result<Vec<usize>> = (0..rank).map(|_| size(key.uint(8)?)).collect();
            let start = start?;
            if start.iter().zip(&d.dims).any(|(s, d)| s >= d) {
                continue; // outside, after the array was made smaller
            }
            let raw = self.block(leaf.child, u64::from(packed))?;
            let raw = unpack(raw, &d.filters, skipped, bytes)?;
            copy_chunk(&raw, number, chunk, &start, &d.dims, &mut values);
        }
        Ok(values)
    }
}

/// One entry of a B-tree.
struct Leaf<'a> {
    key: &'a [u8],
    child: u64,
}

fn check_sizes(offsets: usize, lengths: usize) -> Result<()> {
    let fine = |n| matches!(n, 2 | 4 | 8);
    if fine(offsets) && fine(lengths) {
        Ok(())
    } else {
        Err(Unsupported("addresses of an unusual size"))
    }
}

/// Bytes it takes to write numbers up to `most`.
fn bytes_for(most: u64) -> usize {
    (most.max(1).ilog2() / 8 + 1) as usize
}

/// Text without what pads it, at most 1000 characters.
fn text(raw: &[u8]) -> String {
    let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
    let t = String::from_utf8_lossy(&raw[..end]);
    t.trim().chars().take(1000).collect()
}

/// Copy the part of a chunk that is inside the array.
fn copy_chunk(
    raw: &[u8],
    number: NumberType,
    chunk: &[usize],
    start: &[usize],
    dims: &[usize],
    values: &mut [f32],
) {
    let rank = dims.len();
    if rank == 0 {
        values[0] = number.read(raw) as f32;
        return;
    }
    let last = rank - 1;
    let run = chunk[last].min(dims[last] - start[last]);
    // Every row of the chunk, as an index in each dimension but the last.
    let rows: usize = chunk[..last].iter().product();
    for row in 0..rows {
        let (mut left, mut to, mut step) = (row, 0, dims[last]);
        let mut inside = true;
        for d in (0..last).rev() {
            let at = start[d] + left % chunk[d];
            left /= chunk[d];
            inside &= at < dims[d];
            to += at * step;
            step *= dims[d];
        }
        if !inside {
            continue;
        }
        let from = row * chunk[last] * number.bytes;
        let to = to + start[last];
        for (v, b) in values[to..to + run]
            .iter_mut()
            .zip(raw[from..].chunks_exact(number.bytes))
        {
            *v = number.read(b) as f32;
        }
    }
}

/// Undo the filters of a chunk; what comes out has exactly `bytes` bytes.
fn unpack<'b>(
    raw: &'b [u8],
    filters: &[Filter],
    skipped: u32,
    bytes: usize,
) -> Result<std::borrow::Cow<'b, [u8]>> {
    let mut data = std::borrow::Cow::Borrowed(raw);
    for (i, filter) in filters.iter().enumerate().rev() {
        if skipped >> i & 1 != 0 {
            continue;
        }
        data = match filter {
            // The checksum itself isn't compared: a wrong value does no more
            // harm than a wrong file.
            Filter::Fletcher32 => {
                let n = data.len().checked_sub(4);
                let n = n.ok_or(Damaged("a part of an array is cut off"))?;
                data[..n].to_vec().into()
            }
            Filter::Deflate => {
                let mut out = Vec::new();
                // A checksum may come after it.
                let most = bytes as u64 + 4;
                ZlibDecoder::new(&data[..])
                    .take(most)
                    .read_to_end(&mut out)
                    .map_err(|_| Damaged("a part of an array can't be unpacked"))?;
                out.into()
            }
            Filter::Shuffle { bytes: each } => {
                let each = *each;
                if each == 0 || each > 64 {
                    return Err(Damaged("a filter makes no sense"));
                }
                let n = data.len() / each;
                let mut out = data.to_vec();
                for (b, column) in data.chunks_exact(n.max(1)).take(each).enumerate() {
                    for (i, v) in column.iter().enumerate() {
                        out[i * each + b] = *v;
                    }
                }
                out.into()
            }
        };
    }
    if data.len() < bytes {
        return Err(Damaged("a part of an array is cut off"));
    }
    Ok(match data {
        std::borrow::Cow::Borrowed(d) => d[..bytes].into(),
        std::borrow::Cow::Owned(mut d) => {
            d.truncate(bytes);
            d.into()
        }
    })
}

/// A fractal heap: where the newer style keeps links and attributes when an
/// object has many.
struct Heap {
    id_bytes: usize,
    /// Most bytes of an object in a block of the heap.
    max_managed: u64,
    offset_bits: u64,
    width: u64,
    start: u64,
    max_direct: u64,
    root: u64,
    /// Rows in the root block if it points at others; 0 if it has the objects.
    rows: u64,
}

impl Heap {
    fn open(file: &Hdf5File, address: u64) -> Result<Self> {
        let (o, l) = (file.offset_bytes, file.length_bytes);
        let mut c = file.at(address)?;
        c.expect(b"FRHP", "a list of texts is missing")?;
        c.skip(1)?;
        let id_bytes = usize::from(c.u16()?);
        let filters = c.u16()?;
        c.skip(1)?;
        let max_managed = u64::from(c.u32()?);
        c.skip(l + o + l + o + 8 * l)?;
        let width = u64::from(c.u16()?);
        let start = c.uint(l)?;
        let max_direct = c.uint(l)?;
        let offset_bits = u64::from(c.u16()?);
        c.skip(2)?;
        let root = c.address(o)?;
        let rows = u64::from(c.u16()?);
        if filters != 0 {
            return Err(Unsupported("compressed names"));
        }
        let fine = (2..=64).contains(&id_bytes)
            && width.is_power_of_two()
            && start.is_power_of_two()
            && max_direct.is_power_of_two()
            && start <= max_direct
            && max_direct < 1 << 32
            && offset_bits > 0
            && offset_bits <= 64;
        if !fine {
            return Err(Damaged("a list of texts makes no sense"));
        }
        Ok(Self {
            id_bytes,
            max_managed,
            offset_bits,
            width,
            start,
            max_direct,
            root,
            rows,
        })
    }

    fn row_bytes(&self, row: u64) -> Result<u64> {
        let doubled = u32::try_from(row.saturating_sub(1)).ok();
        doubled
            .and_then(|d| self.start.checked_shl(d))
            .filter(|b| *b >= self.start)
            .ok_or(Damaged("a list of texts makes no sense"))
    }

    /// The object with this id.
    fn object<'a>(&self, file: &Hdf5File<'a>, id: &[u8]) -> Result<&'a [u8]> {
        let mut c = Cursor::new(id);
        if c.u8()? & 0x30 != 0 {
            return Err(Unsupported("a text of unusual size"));
        }
        let mut offset = c.uint(self.offset_bits.div_ceil(8) as usize)?;
        let bytes = bytes_for(self.max_managed).min(self.max_direct.ilog2().div_ceil(8) as usize);
        let length = c.uint(bytes)?;
        let (mut block, mut rows) = (self.root, self.rows);
        // Blocks of blocks are nested a few deep at most.
        for _ in 0..8 {
            if rows == 0 {
                // The offset counts from the block's own start.
                let at = block
                    .checked_add(offset)
                    .ok_or(Damaged("a text is missing"))?;
                return file.block(at, length);
            }
            let direct = u64::from(self.max_direct.ilog2() - self.start.ilog2()) + 2;
            let (mut row, mut before) = (0, 0u64);
            let (bytes, column) = loop {
                if row >= rows {
                    return Err(Damaged("a text is missing"));
                }
                let bytes = self.row_bytes(row)?;
                let all = bytes.saturating_mul(self.width);
                if offset - before < all {
                    break (bytes, (offset - before) / bytes);
                }
                before += all;
                row += 1;
            };
            let mut c = file.at(block)?;
            c.expect(b"FHIB", "a list of texts is missing")?;
            c.skip(1 + file.offset_bytes + self.offset_bits.div_ceil(8) as usize)?;
            let entry = size(row * self.width + column)?;
            c.skip(entry.saturating_mul(file.offset_bytes))?;
            block = c.address(file.offset_bytes)?;
            offset = offset - before - column * bytes;
            rows = if row < direct {
                0
            } else {
                let first_row = self.start.saturating_mul(self.width);
                u64::from(bytes.ilog2().saturating_sub(first_row.ilog2())) + 1
            };
        }
        Err(Damaged("a list of texts has no end"))
    }
}
