/*
 * Argon: a middleweight general-purpose language with a bytecode compiler and a stack-based VM.
 * Copyright (C) 2026 Jeck Christopher Anog
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

use super::maps::MapData;
use super::value::{ArrayData, CellRef, StructData, Value};
use crate::ast::Type;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    pub enabled: bool,
    pub min_threshold: usize,
    pub growth: f64,
}

impl Config {
    pub const DEFAULT: Config = Config {
        enabled: true,
        min_threshold: 10_000,
        growth: 2.0,
    };

    pub const STRESS: Config = Config {
        enabled: true,
        min_threshold: 1,
        growth: 0.0,
    };

    pub const DISABLED: Config = Config {
        enabled: false,
        min_threshold: 10_000,
        growth: 2.0,
    };

    pub fn current() -> Config {
        if let Some(config) = OVERRIDE.with(Cell::get) {
            return config;
        }
        let mut config = Config::DEFAULT;
        if let Ok(text) = std::env::var("ARGON_GC_MIN") {
            if let Ok(n) = text.trim().parse::<usize>() {
                config.min_threshold = n.max(1);
            }
        }
        if let Ok(text) = std::env::var("ARGON_GC_GROWTH") {
            if let Ok(f) = text.trim().parse::<f64>() {
                if f.is_finite() && f >= 0.0 {
                    config.growth = f;
                }
            }
        }
        config.enabled = match SWITCH.load(Ordering::Relaxed) {
            SWITCH_OFF => false,
            SWITCH_ON => true,
            _ => match std::env::var("ARGON_GC") {
                Ok(text) => !matches!(
                    text.trim().to_ascii_lowercase().as_str(),
                    "0" | "off" | "false" | "no"
                ),
                Err(_) => Config::DEFAULT.enabled,
            },
        };
        config
    }
}

const SWITCH_UNSET: u8 = 0;
const SWITCH_OFF: u8 = 1;
const SWITCH_ON: u8 = 2;

static SWITCH: AtomicU8 = AtomicU8::new(SWITCH_UNSET);

pub fn set_enabled(enabled: bool) {
    SWITCH.store(if enabled { SWITCH_ON } else { SWITCH_OFF }, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// All completed collections, young and full.
    pub collections: u64,
    /// How many of them only looked at recently created containers.
    pub young_collections: u64,
    /// The most containers ever registered at once.
    pub peak_registered: u64,
    pub aborted: u64,
    pub tracked: u64,
    pub freed_objects: u64,
    pub live_after_last: u64,
    pub total_pause_ns: u64,
    pub max_pause_ns: u64,
}

impl Stats {
    const ZERO: Stats = Stats {
        collections: 0,
        young_collections: 0,
        peak_registered: 0,
        aborted: 0,
        tracked: 0,
        freed_objects: 0,
        live_after_last: 0,
        total_pause_ns: 0,
        max_pause_ns: 0,
    };
}

impl std::fmt::Display for Stats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "gc: {} collections, {} containers tracked, {} cyclic containers freed, {} live after last, \
             pause total {:.3} ms, max {:.3} ms, average {:.3} ms, {} young collections, \
             peak {} registered",
            self.collections,
            self.tracked,
            self.freed_objects,
            self.live_after_last,
            self.total_pause_ns as f64 / 1e6,
            self.max_pause_ns as f64 / 1e6,
            self.total_pause_ns as f64 / 1e6 / (self.collections.max(1) as f64),
            self.young_collections,
            self.peak_registered,
        )
    }
}

/// The registered containers of one generation.
struct Generation {
    arrays: Vec<Weak<RefCell<ArrayData>>>,
    maps: Vec<Weak<RefCell<MapData>>>,
    structs: Vec<Weak<StructData>>,
    cells: Vec<Weak<RefCell<Option<Value>>>>,
}

impl Generation {
    const fn new() -> Generation {
        Generation {
            arrays: Vec::new(),
            maps: Vec::new(),
            structs: Vec::new(),
            cells: Vec::new(),
        }
    }

    fn len(&self) -> usize {
        self.arrays.len() + self.maps.len() + self.structs.len() + self.cells.len()
    }

    fn append(&mut self, other: &mut Generation) {
        self.arrays.append(&mut other.arrays);
        self.maps.append(&mut other.maps);
        self.structs.append(&mut other.structs);
        self.cells.append(&mut other.cells);
    }
}

struct Registry {
    active: bool,
    /// Created since the last collection.
    young: Generation,
    /// Survived at least one collection; only a full collection looks at these again.
    old: Generation,
    pending: usize,
    /// A collection is due when `pending` reaches this.
    threshold: usize,
    /// The next collection is a full one once the old generation reaches this.
    full_threshold: usize,
    generational: bool,
    config: Config,
}

impl Registry {
    const fn new() -> Registry {
        Registry {
            active: false,
            young: Generation::new(),
            old: Generation::new(),
            pending: 0,
            threshold: usize::MAX,
            full_threshold: usize::MAX,
            generational: false,
            config: Config::DEFAULT,
        }
    }
}

thread_local! {
    static REGISTRY: RefCell<Registry> = const { RefCell::new(Registry::new()) };
    static STATS: Cell<Stats> = const { Cell::new(Stats::ZERO) };
    static DUE: Cell<bool> = const { Cell::new(false) };
    static REQUESTED: Cell<bool> = const { Cell::new(false) };
    static OVERRIDE: Cell<Option<Config>> = const { Cell::new(None) };
}

pub fn stats() -> Stats {
    STATS.with(Cell::get)
}

pub fn snapshot() -> Stats {
    let mut stats = stats();
    stats.tracked += REGISTRY.with(|r| r.try_borrow().map_or(0, |r| r.pending)) as u64;
    stats
}

pub fn is_active() -> bool {
    REGISTRY.with(|r| r.try_borrow().map_or(false, |r| r.active))
}

pub fn request_collect() {
    if is_active() {
        REQUESTED.with(|flag| flag.set(true));
    }
}

pub fn take_request() -> bool {
    REQUESTED.with(|flag| flag.replace(false))
}

pub fn reset_stats() {
    STATS.with(|s| s.set(Stats::ZERO));
}

pub fn with_config<T>(config: Config, body: impl FnOnce() -> T) -> T {
    struct Restore(Option<Config>);
    impl Drop for Restore {
        fn drop(&mut self) {
            OVERRIDE.with(|o| o.set(self.0));
        }
    }
    let _restore = Restore(OVERRIDE.with(|o| o.replace(Some(config))));
    body()
}

pub fn registry_len() -> usize {
    REGISTRY.with(|r| r.try_borrow().map_or(0, |r| r.young.len() + r.old.len()))
}

/// `ARGON_GC_GENERATIONAL=1` adds young collections between full ones. Off by default: in
/// the benchmarks it helped one program and slowed others.
fn generational_requested() -> bool {
    std::env::var("ARGON_GC_GENERATIONAL").map_or(false, |v| v.trim() == "1")
}

/// Whether the collection that is due must trace the whole heap.
pub fn full_due() -> bool {
    REGISTRY.with(|r| {
        r.try_borrow()
            .map_or(true, |r| !r.generational || r.old.len() >= r.full_threshold)
    })
}

pub struct Session {
    _not_send: std::marker::PhantomData<*const ()>,
}

impl Session {
    pub fn begin() -> Option<Session> {
        let config = Config::current();
        if !config.enabled {
            return None;
        }
        REGISTRY.with(|r| {
            let mut r = r.try_borrow_mut().ok()?;
            if r.active {
                return None;
            }
            r.active = true;
            r.pending = 0;
            r.threshold = config.min_threshold.max(1);
            r.full_threshold = r.threshold;
            r.generational = generational_requested();
            r.config = config;
            DUE.with(|d| d.set(false));
            Some(Session {
                _not_send: std::marker::PhantomData,
            })
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let (young, old, recorded) = REGISTRY.with(|r| {
            let mut r = r.borrow_mut();
            r.active = false;
            let recorded = std::mem::take(&mut r.pending);
            (
                std::mem::replace(&mut r.young, Generation::new()),
                std::mem::replace(&mut r.old, Generation::new()),
                recorded,
            )
        });
        STATS.with(|cell| {
            let mut s = cell.get();
            s.tracked += recorded as u64;
            s.peak_registered = s.peak_registered.max((young.len() + old.len()) as u64);
            cell.set(s);
        });
        DUE.with(|d| d.set(false));
        drop((young, old));
    }
}

#[inline]
fn note_created(r: &mut Registry) {
    r.pending += 1;
    if r.pending >= r.threshold {
        DUE.with(|d| d.set(true));
    }
}

#[inline]
pub(super) fn track_array(array: &Rc<RefCell<ArrayData>>) {
    REGISTRY.with(|r| {
        if let Ok(mut r) = r.try_borrow_mut() {
            if r.active {
                r.young.arrays.push(Rc::downgrade(array));
                note_created(&mut r);
            }
        }
    });
}

#[inline]
pub(super) fn track_map(map: &Rc<RefCell<MapData>>) {
    REGISTRY.with(|r| {
        if let Ok(mut r) = r.try_borrow_mut() {
            if r.active {
                r.young.maps.push(Rc::downgrade(map));
                note_created(&mut r);
            }
        }
    });
}

#[inline]
pub(super) fn track_struct(data: &Rc<StructData>) {
    REGISTRY.with(|r| {
        if let Ok(mut r) = r.try_borrow_mut() {
            if r.active {
                r.young.structs.push(Rc::downgrade(data));
                note_created(&mut r);
            }
        }
    });
}

#[inline]
pub(super) fn track_cell(cell: &CellRef) {
    REGISTRY.with(|r| {
        if let Ok(mut r) = r.try_borrow_mut() {
            if r.active {
                r.young.cells.push(Rc::downgrade(cell));
                note_created(&mut r);
            }
        }
    });
}

pub(super) fn values_may_hold_containers(value_type: Type) -> bool {
    !matches!(
        value_type,
        Type::Int
            | Type::Float
            | Type::String
            | Type::Bool
            | Type::Null
            | Type::Nullable(_)
            | Type::ArrayOf(_)
    )
}

#[inline]
pub fn due() -> bool {
    DUE.with(Cell::get)
}

#[derive(Default)]
struct AddressHasher(u64);

impl Hasher for AddressHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0.rotate_left(5) ^ u64::from(byte)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
    }
    fn write_usize(&mut self, n: usize) {
        self.0 = ((n >> 4) as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(26);
    }
}

type AddressSet = HashSet<usize, BuildHasherDefault<AddressHasher>>;

#[derive(Default)]
struct Marker {
    seen: AddressSet,
    work: Vec<Value>,
}

fn address<T: ?Sized>(rc: &Rc<T>) -> usize {
    Rc::as_ptr(rc) as *const () as usize
}

impl Marker {
    fn visit(&mut self, value: &Value) {
        let address = match value {
            Value::Array(rc) => address(rc),
            Value::Map(rc) => address(rc),
            Value::Struct(rc) => address(rc),
            Value::Enum(rc) => address(rc),
            Value::Function(rc) => address(rc),
            Value::Cell(rc) => address(rc),
            _ => return,
        };
        if self.seen.insert(address) {
            self.work.push(value.clone());
        }
    }

    fn drain(&mut self) -> bool {
        let mut complete = true;
        while let Some(value) = self.work.pop() {
            match &value {
                Value::Array(rc) => match rc.try_borrow() {
                    Ok(data) if data.elem.is_some() => {}
                    Ok(data) => data.items.iter().for_each(|item| self.visit(item)),
                    Err(_) => complete = false,
                },
                Value::Map(rc) => match rc.try_borrow() {
                    Ok(data) => data.entries().for_each(|(key, item)| {
                        self.visit(key);
                        self.visit(item);
                    }),
                    Err(_) => complete = false,
                },
                Value::Struct(rc) => match rc.fields.try_borrow() {
                    Ok(fields) => fields.iter().for_each(|item| self.visit(item)),
                    Err(_) => complete = false,
                },
                Value::Enum(rc) => rc.payload.iter().for_each(|item| self.visit(item)),
                Value::Function(rc) => rc.captured.iter().for_each(|item| self.visit(item)),
                Value::Cell(rc) => match rc.try_borrow() {
                    Ok(content) => {
                        if let Some(item) = content.as_ref() {
                            self.visit(item);
                        }
                    }
                    Err(_) => complete = false,
                },
                _ => {}
            }
        }
        complete
    }
}

pub fn collect<'v>(roots: impl Iterator<Item = &'v Value>) -> usize {
    let started = Instant::now();
    let (mut all, config, recorded) = REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let recorded = std::mem::take(&mut r.pending);
        let mut all = std::mem::replace(&mut r.old, Generation::new());
        all.append(&mut r.young);
        (all, r.config, recorded)
    });
    let registered = all.len();
    let Generation { mut arrays, mut maps, mut structs, mut cells } = std::mem::replace(&mut all, Generation::new());
    DUE.with(|d| d.set(false));

    let mut marker = Marker::default();
    for root in roots {
        marker.visit(root);
    }
    let complete = marker.drain();

    let mut garbage_arrays = Vec::new();
    let mut garbage_maps = Vec::new();
    let mut garbage_structs = Vec::new();
    let mut garbage_cells = Vec::new();
    if complete {
        arrays.retain(|weak| match weak.upgrade() {
            None => false,
            Some(rc) if marker.seen.contains(&address(&rc)) => true,
            Some(rc) => {
                garbage_arrays.push(rc);
                false
            }
        });
        maps.retain(|weak| match weak.upgrade() {
            None => false,
            Some(rc) if marker.seen.contains(&address(&rc)) => true,
            Some(rc) => {
                garbage_maps.push(rc);
                false
            }
        });
        structs.retain(|weak| match weak.upgrade() {
            None => false,
            Some(rc) if marker.seen.contains(&address(&rc)) => true,
            Some(rc) => {
                garbage_structs.push(rc);
                false
            }
        });
        cells.retain(|weak| match weak.upgrade() {
            None => false,
            Some(rc) if marker.seen.contains(&address(&rc)) => true,
            Some(rc) => {
                garbage_cells.push(rc);
                false
            }
        });
    } else {
        arrays.retain(|weak| weak.strong_count() > 0);
        maps.retain(|weak| weak.strong_count() > 0);
        structs.retain(|weak| weak.strong_count() > 0);
        cells.retain(|weak| weak.strong_count() > 0);
    }
    drop(marker);

    let freed =
        garbage_arrays.len() + garbage_maps.len() + garbage_structs.len() + garbage_cells.len();

    let mut contents: Vec<Value> = Vec::new();
    for array in &garbage_arrays {
        if let Ok(mut data) = array.try_borrow_mut() {
            contents.append(&mut data.items);
        }
    }
    for map in &garbage_maps {
        if let Ok(mut data) = map.try_borrow_mut() {
            data.drain_values(&mut contents);
        }
    }
    for data in &garbage_structs {
        if let Ok(mut fields) = data.fields.try_borrow_mut() {
            contents.append(&mut fields);
        }
    }
    for cell in &garbage_cells {
        if let Ok(mut content) = cell.try_borrow_mut() {
            contents.extend(content.take());
        }
    }
    drop(contents);
    drop(garbage_cells);
    drop(garbage_arrays);
    drop(garbage_maps);
    drop(garbage_structs);

    let mut survivors = Generation { arrays, maps, structs, cells };
    let live = survivors.len();
    REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        survivors.append(&mut r.old);
        r.old = survivors;
        r.full_threshold = config
            .min_threshold
            .max((live as f64 * config.growth) as usize)
            .max(1);
        r.threshold = if r.generational {
            config.min_threshold.max(1)
        } else {
            r.full_threshold
        };
    });

    let pause = started.elapsed().as_nanos() as u64;
    STATS.with(|cell| {
        let mut s = cell.get();
        if complete {
            s.collections += 1;
        } else {
            s.aborted += 1;
        }
        s.tracked += recorded as u64;
        s.peak_registered = s.peak_registered.max(registered as u64);
        s.freed_objects += freed as u64;
        s.live_after_last = live as u64;
        s.total_pause_ns += pause;
        s.max_pause_ns = s.max_pause_ns.max(pause);
        cell.set(s);
    });
    freed
}

/// A registered container held during a young collection.
enum Node {
    Array(Rc<RefCell<ArrayData>>),
    Map(Rc<RefCell<MapData>>),
    Struct(Rc<StructData>),
    Cell(CellRef),
}

impl Node {
    fn address(&self) -> usize {
        match self {
            Node::Array(rc) => address(rc),
            Node::Map(rc) => address(rc),
            Node::Struct(rc) => address(rc),
            Node::Cell(rc) => address(rc),
        }
    }

    /// Strong references other than the one this node holds.
    fn other_references(&self) -> usize {
        let count = match self {
            Node::Array(rc) => Rc::strong_count(rc),
            Node::Map(rc) => Rc::strong_count(rc),
            Node::Struct(rc) => Rc::strong_count(rc),
            Node::Cell(rc) => Rc::strong_count(rc),
        };
        count - 1
    }

    /// Visits the values stored directly in the container; `false` if it is borrowed.
    fn children(&self, mut visit: impl FnMut(&Value)) -> bool {
        match self {
            Node::Array(rc) => rc
                .try_borrow()
                .map(|data| data.items.iter().for_each(visit))
                .is_ok(),
            Node::Map(rc) => rc
                .try_borrow()
                .map(|data| {
                    data.entries().for_each(|(key, item)| {
                        visit(key);
                        visit(item);
                    })
                })
                .is_ok(),
            Node::Struct(rc) => rc
                .fields
                .try_borrow()
                .map(|fields| fields.iter().for_each(visit))
                .is_ok(),
            Node::Cell(rc) => rc
                .try_borrow()
                .map(|content| content.iter().for_each(visit))
                .is_ok(),
        }
    }

    fn empty_into(&self, contents: &mut Vec<Value>) {
        match self {
            Node::Array(rc) => {
                if let Ok(mut data) = rc.try_borrow_mut() {
                    contents.append(&mut data.items);
                }
            }
            Node::Map(rc) => {
                if let Ok(mut data) = rc.try_borrow_mut() {
                    data.drain_values(contents);
                }
            }
            Node::Struct(rc) => {
                if let Ok(mut fields) = rc.fields.try_borrow_mut() {
                    contents.append(&mut fields);
                }
            }
            Node::Cell(rc) => {
                if let Ok(mut content) = rc.try_borrow_mut() {
                    contents.extend(content.take());
                }
            }
        }
    }

    fn remember(&self, generation: &mut Generation) {
        match self {
            Node::Array(rc) => generation.arrays.push(Rc::downgrade(rc)),
            Node::Map(rc) => generation.maps.push(Rc::downgrade(rc)),
            Node::Struct(rc) => generation.structs.push(Rc::downgrade(rc)),
            Node::Cell(rc) => generation.cells.push(Rc::downgrade(rc)),
        }
    }
}

fn value_address(value: &Value) -> Option<usize> {
    match value {
        Value::Array(rc) => Some(address(rc)),
        Value::Map(rc) => Some(address(rc)),
        Value::Struct(rc) => Some(address(rc)),
        Value::Cell(rc) => Some(address(rc)),
        _ => None,
    }
}

/// Collects cycles made only of containers created since the last collection, without tracing
/// the rest of the heap and without any roots or write barriers.
///
/// Every strong reference is counted by `Rc`. Take away the references that young containers
/// hold to each other: a young container with references left over is held from outside (the
/// stack, a local, an older container, an enum, a closure) and is kept, together with all it
/// reaches. What remains can only be reached from itself. A reference this pass cannot see
/// through makes it keep more, never less.
pub fn collect_young() -> usize {
    let started = Instant::now();
    let (young, config, recorded, registered) = REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        let recorded = std::mem::take(&mut r.pending);
        let registered = r.young.len() + r.old.len();
        let young = std::mem::replace(&mut r.young, Generation::new());
        (young, r.config, recorded, registered)
    });
    DUE.with(|d| d.set(false));

    let mut nodes: Vec<Node> = Vec::with_capacity(young.len());
    nodes.extend(young.arrays.iter().filter_map(Weak::upgrade).map(Node::Array));
    nodes.extend(young.maps.iter().filter_map(Weak::upgrade).map(Node::Map));
    nodes.extend(young.structs.iter().filter_map(Weak::upgrade).map(Node::Struct));
    nodes.extend(young.cells.iter().filter_map(Weak::upgrade).map(Node::Cell));
    // Dropping the dead weak handles lets the allocator reuse their memory.
    drop(young);

    let index: HashMap<usize, usize, BuildHasherDefault<AddressHasher>> = nodes
        .iter()
        .enumerate()
        .map(|(i, node)| (node.address(), i))
        .collect();
    let mut outside: Vec<usize> = nodes.iter().map(Node::other_references).collect();
    let mut reached = vec![false; nodes.len()];
    let mut work: Vec<usize> = Vec::new();
    for (i, node) in nodes.iter().enumerate() {
        let readable = node.children(|child| {
            if let Some(&j) = value_address(child).and_then(|a| index.get(&a)) {
                outside[j] = outside[j].saturating_sub(1);
            }
        });
        if !readable {
            reached[i] = true;
            work.push(i);
        }
    }
    for i in 0..nodes.len() {
        if outside[i] > 0 && !reached[i] {
            reached[i] = true;
            work.push(i);
        }
    }
    while let Some(i) = work.pop() {
        nodes[i].children(|child| {
            if let Some(&j) = value_address(child).and_then(|a| index.get(&a)) {
                if !std::mem::replace(&mut reached[j], true) {
                    work.push(j);
                }
            }
        });
    }

    let mut survivors = Generation::new();
    let mut contents = Vec::new();
    let mut freed = 0;
    for (node, &live) in nodes.iter().zip(&reached) {
        if live {
            node.remember(&mut survivors);
        } else {
            node.empty_into(&mut contents);
            freed += 1;
        }
    }
    drop(contents);
    drop(nodes);

    let live = REGISTRY.with(|r| {
        let mut r = r.borrow_mut();
        r.old.append(&mut survivors);
        r.threshold = config.min_threshold.max(1);
        r.old.len()
    });

    let pause = started.elapsed().as_nanos() as u64;
    STATS.with(|cell| {
        let mut s = cell.get();
        s.collections += 1;
        s.young_collections += 1;
        s.tracked += recorded as u64;
        s.peak_registered = s.peak_registered.max(registered as u64);
        s.freed_objects += freed as u64;
        s.live_after_last = live as u64;
        s.total_pause_ns += pause;
        s.max_pause_ns = s.max_pause_ns.max(pause);
        cell.set(s);
    });
    freed
}
