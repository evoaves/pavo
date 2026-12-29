//! The shared ledger of cache memory (ADR 0017, decisions 12 and 12.1 to 12.4): registers caches, reserves bytes before
//! allocating, splits the quota by kind, and holds the memory profile and the pressure level. Plain data; it calls
//! neither `wgpu` nor `winit`.
//!
//! The ledger only KEEPS ACCOUNTS: it does not allocate and never frees anyone's memory. Cache owners cooperate: they
//! register ([`MemoryLedger::register_cache`]) and call [`MemoryLedger::try_reserve`] BEFORE anything that increases
//! the memory they keep; when refused, they evict their own LRU entries and ask again exactly once; when refused again,
//! they take the path without a cache (the entry is not stored). When they evict or shrink, they call
//! [`MemoryLedger::release`]; each frame they correct the ledger with the real numbers through
//! [`MemoryLedger::report_cache`].
//!
//! `ResourceBudget` is still the hard limit of the renderer; the ledger is a second, independent layer.
//!
//! ```
//! use pavo_engine::memory::{CacheDesc, CacheKind, MemoryLedger, Reservation};
//!
//! let mut ledger = MemoryLedger::new();
//! let cache = ledger
//!     .register_cache(CacheDesc::new("app.rows", CacheKind::DisplayList))
//!     .unwrap();
//! // Balanced: DisplayList has 16 MiB, and a single cache gets the whole limit.
//! assert_eq!(ledger.cache_quota(&cache), 16 << 20);
//! assert_eq!(ledger.try_reserve(&cache, 4096), Reservation::Granted);
//! ledger.release(&cache, 4096);
//! ledger.unregister_cache(cache).unwrap();
//! ```

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

/// Một MiB.
const MIB: u64 = 1024 * 1024;

/// Số loại cache ([`CacheKind::ALL`]).
const KIND_COUNT: usize = 6;

/// The interim limit of the kind [`CacheKind::TextLayout`] in EVERY profile: 32 MiB, kept until all three steps of ADR
/// 0017, decision 13 are done (real accounting, an independent measurement, and the hit rate curve of the benchmark).
pub const TEXT_LAYOUT_INTERIM_LIMIT: u64 = 32 * MIB;

/// Mã sổ kế tiếp (duy nhất trong tiến trình): handle của sổ khác bị nhận ra nhờ mã này.
static NEXT_LEDGER_ID: AtomicU64 = AtomicU64::new(1);

/// The memory profile: chooses the row of limits by kind (table at [`limit_for`]). It limits the CACHES, not the total
/// RAM of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum MemoryProfile {
    /// Least memory; also the level used temporarily under pressure.
    LowMemory,
    /// The default (ADR 0017, question Q11).
    #[default]
    Balanced,
    /// Most cache memory.
    Performance,
}

/// The kind of a cache. The limit is set per kind and then split between all live caches of that kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CacheKind {
    /// Layout caches of the UI (CPU).
    UiLayout,
    /// `DisplayList` caches (CPU).
    DisplayList,
    /// Text layout caches (CPU), including the cache of `TextSystem`.
    TextLayout,
    /// Textures kept between frames (GPU): the viewport pool and the retained target `R`.
    GpuLayer,
    /// The glyph atlas: only recorded, no limit, `try_reserve` is always `Granted`.
    Atlas,
    /// Any other kind: only recorded, like [`CacheKind::Atlas`]. A cache that needs a limit must have its own row.
    Other,
}

impl CacheKind {
    /// All kinds, in a fixed order (the order of [`MemoryStats::kinds`]).
    pub const ALL: [Self; KIND_COUNT] = [
        Self::UiLayout,
        Self::DisplayList,
        Self::TextLayout,
        Self::GpuLayer,
        Self::Atlas,
        Self::Other,
    ];

    const fn index(self) -> usize {
        match self {
            Self::UiLayout => 0,
            Self::DisplayList => 1,
            Self::TextLayout => 2,
            Self::GpuLayer => 3,
            Self::Atlas => 4,
            Self::Other => 5,
        }
    }
}

/// The memory pressure level. The engine changes the level and sends `PlatformEvent::MemoryPressure` so that the UI
/// cuts its caches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum MemoryPressure {
    /// Normal: limits follow the profile.
    #[default]
    Normal,
    /// The window has been covered (`Occluded`) or minimized without a break for long enough ("hidden for long", 30
    /// seconds): the limits drop temporarily to the `LowMemory` row, and the limit of [`CacheKind::GpuLayer`] drops to
    /// 0 (ADR 0017, question Q8).
    Hidden,
    /// The system is short of memory: the limits drop temporarily to the `LowMemory` row (GPU Layer keeps the
    /// `LowMemory` value).
    Low,
}

/// Hạn mức của loại `kind` dưới hồ sơ `profile`, chưa tính áp lực. `None` là vô hạn (chỉ ghi nhận).
const fn profile_limit(kind: CacheKind, profile: MemoryProfile) -> Option<u64> {
    let (low, balanced, performance) = match kind {
        CacheKind::UiLayout => (4, 8, 16),
        CacheKind::DisplayList => (4, 16, 32),
        // QĐ-13: hàng 8/16/32 MiB chỉ có hiệu lực sau khi có số đo; trước đó 32 MiB ở mọi hồ sơ.
        CacheKind::TextLayout => return Some(TEXT_LAYOUT_INTERIM_LIMIT),
        CacheKind::GpuLayer => (16, 64, 128),
        CacheKind::Atlas | CacheKind::Other => return None,
    };
    Some(
        MIB * match profile {
            MemoryProfile::LowMemory => low,
            MemoryProfile::Balanced => balanced,
            MemoryProfile::Performance => performance,
        },
    )
}

/// The limit `L_k` (bytes) of the kind `kind` under the profile `profile` and the pressure level `pressure`; `None`
/// means no limit ([`CacheKind::Atlas`], [`CacheKind::Other`]).
///
/// | Kind | LowMemory | Balanced (default) | Performance |
/// |---|---|---|---|
/// | `UiLayout` | 4 MiB | 8 MiB | 16 MiB |
/// | `DisplayList` | 4 MiB | 16 MiB | 32 MiB |
/// | `TextLayout` | 32 MiB | 32 MiB | 32 MiB |
/// | `GpuLayer` | 16 MiB | 64 MiB | 128 MiB |
/// | `Atlas`, `Other` | no limit | no limit | no limit |
///
/// `TextLayout` keeps [`TEXT_LAYOUT_INTERIM_LIMIT`] until ADR 0017, decision 13 is done. The pressure
/// [`MemoryPressure::Low`] takes the smaller value of the profile and `LowMemory`; [`MemoryPressure::Hidden`] does the
/// same and also sets `GpuLayer` to 0.
///
/// ```
/// use pavo_engine::memory::{CacheKind, MemoryPressure, MemoryProfile, limit_for};
///
/// let gpu = limit_for(CacheKind::GpuLayer, MemoryProfile::Performance, MemoryPressure::Normal);
/// assert_eq!(gpu, Some(128 << 20));
/// let hidden = limit_for(CacheKind::GpuLayer, MemoryProfile::Performance, MemoryPressure::Hidden);
/// assert_eq!(hidden, Some(0));
/// let low = limit_for(CacheKind::DisplayList, MemoryProfile::Performance, MemoryPressure::Low);
/// assert_eq!(low, Some(4 << 20));
/// assert_eq!(limit_for(CacheKind::Atlas, MemoryProfile::LowMemory, MemoryPressure::Hidden), None);
/// ```
pub const fn limit_for(
    kind: CacheKind,
    profile: MemoryProfile,
    pressure: MemoryPressure,
) -> Option<u64> {
    let Some(normal) = profile_limit(kind, profile) else {
        return None;
    };
    let Some(low) = profile_limit(kind, MemoryProfile::LowMemory) else {
        return Some(normal);
    };
    let lowered = if normal < low { normal } else { low };
    match pressure {
        MemoryPressure::Normal => Some(normal),
        MemoryPressure::Low => Some(lowered),
        MemoryPressure::Hidden => {
            if matches!(kind, CacheKind::GpuLayer) {
                Some(0)
            } else {
                Some(lowered)
            }
        }
    }
}

/// Describes a cache at registration. Its identity is the pair `(name, instance)`.
///
/// `#[non_exhaustive]`: outside the crate, build it with [`CacheDesc::new`] and the `with_*` functions.
///
/// ```
/// use pavo_engine::memory::{CacheDesc, CacheKind};
///
/// let desc = CacheDesc::new("ui.tab", CacheKind::UiLayout)
///     .with_instance(7)
///     .with_weight(0)
///     .with_min_bytes(1 << 20);
/// assert_eq!((desc.instance, desc.weight, desc.min_bytes), (7, 1, 1 << 20));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CacheDesc {
    /// The stable name of the cache (for example `"ui.layout"`).
    pub name: &'static str,
    /// The instance, chosen EXPLICITLY by the cache owner (a window id, a tab id...), 0 by default.
    pub instance: u64,
    /// The kind of the cache.
    pub kind: CacheKind,
    /// The weight when the limit of the kind is split, ≥ 1 (1 by default).
    pub weight: u32,
    /// The floor of the quota (bytes), 0 by default.
    pub min_bytes: u64,
}

impl CacheDesc {
    /// A description with `instance = 0`, `weight = 1`, `min_bytes = 0`.
    pub const fn new(name: &'static str, kind: CacheKind) -> Self {
        Self {
            name,
            instance: 0,
            kind,
            weight: 1,
            min_bytes: 0,
        }
    }

    /// Changes the instance.
    #[must_use]
    pub const fn with_instance(mut self, instance: u64) -> Self {
        self.instance = instance;
        self
    }

    /// Changes the weight; 0 is raised to 1.
    #[must_use]
    pub const fn with_weight(mut self, weight: u32) -> Self {
        self.weight = if weight == 0 { 1 } else { weight };
        self
    }

    /// Changes the floor of the quota (bytes).
    #[must_use]
    pub const fn with_min_bytes(mut self, bytes: u64) -> Self {
        self.min_bytes = bytes;
        self
    }
}

/// The handle of ONE registered cache. The cache owner keeps its only handle and does not give it away; it unregisters
/// with [`MemoryLedger::unregister_cache`] (which consumes the handle; with the wrong ledger, the handle comes back in
/// `Err`). If it is dropped without unregistering, the ledger finds it at the next [`MemoryLedger::sweep_orphans`] (the
/// window and headless paths sweep at the start of each event), gives the bytes back to the kind and increases
/// [`MemoryStats::caches_orphaned`].
///
/// Inside: the ledger id, the slot, the generation of the slot and an `Arc<()>` that means "still alive" (the ledger
/// keeps a `Weak`). A handle of another ledger or of an old generation changes nothing in the ledger and increases
/// [`MemoryStats::invalid_handle_uses`].
///
/// It is NOT `Clone` and NOT `Copy`:
///
/// ```compile_fail,E0599
/// use pavo_engine::memory::{CacheDesc, CacheKind, MemoryLedger};
///
/// let mut ledger = MemoryLedger::new();
/// let handle = ledger.register_cache(CacheDesc::new("a", CacheKind::Other)).unwrap();
/// let _second = handle.clone();
/// ```
#[derive(Debug)]
pub struct CacheHandle {
    ledger: u64,
    slot: u32,
    generation: u32,
    _alive: Arc<()>,
}

/// Tiền tố tên dành cho cache của engine (`"pavo.text_layout"`, `"pavo.viewport_pool"`...): app
/// không đăng ký được tên bắt đầu bằng tiền tố này, kể cả khi cache của engine chưa đăng ký (bộ vẽ
/// tạo lười), nên engine luôn đăng ký được cache của nó.
const ENGINE_PREFIX: &str = "pavo.";

/// An error when registering a cache.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CacheError {
    /// The pair `(name, instance)` already has a live cache in this ledger.
    DuplicateName {
        /// The duplicate name.
        name: &'static str,
        /// The duplicate instance.
        instance: u64,
    },
    /// The name starts with `"pavo."`, which is reserved for the caches of the engine.
    ReservedName {
        /// The refused name.
        name: &'static str,
    },
}

impl fmt::Display for CacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateName { name, instance } => {
                write!(
                    f,
                    "cache `{name}` instance {instance} is already registered"
                )
            }
            Self::ReservedName { name } => {
                write!(
                    f,
                    "cache name `{name}` uses the `{ENGINE_PREFIX}` prefix reserved for the engine"
                )
            }
        }
    }
}

impl std::error::Error for CacheError {}

/// The result of [`MemoryLedger::try_reserve`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Reservation {
    /// Granted: the bytes have been added to what the cache holds.
    Granted,
    /// Refused; nothing changes. The cache owner gives back at least `shortfall` bytes (by evicting its own entries)
    /// and asks again once.
    Denied {
        /// The number of missing bytes.
        shortfall: u64,
    },
}

impl Reservation {
    /// `true` if granted.
    pub const fn is_granted(self) -> bool {
        matches!(self, Self::Granted)
    }
}

/// The numbers of one live cache.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CacheStats {
    /// The name given at registration.
    pub name: &'static str,
    /// The instance given at registration.
    pub instance: u64,
    /// The kind.
    pub kind: CacheKind,
    /// The current weight.
    pub weight: u32,
    /// The floor of the quota.
    pub min_bytes: u64,
    /// Bytes held according to the ledger (reserved, including the part not used yet, or the latest reported number).
    pub held: u64,
    /// The current quota `q_i`; `u64::MAX` for a kind without a limit.
    pub quota: u64,
    /// The number of entries in the latest report.
    pub entries: u64,
    /// How many times `try_reserve` was refused (accumulated).
    pub reserve_denied: u64,
    /// How many times `report_cache` reported more than the quota (accumulated).
    pub over_quota_reports: u64,
}

/// The numbers of one kind of cache.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct KindStats {
    /// The kind.
    pub kind: CacheKind,
    /// The limit `L_k` of the kind after pressure; `None` means no limit.
    pub limit: Option<u64>,
    /// The total bytes `H_k` held by all live caches of the kind.
    pub held: u64,
    /// The number of live caches of the kind.
    pub caches: usize,
    /// The sum of the floors is above `L_k`: the quotas were scaled down in proportion to the floors (decision 12.2).
    pub floors_unmet: bool,
}

/// A snapshot of the ledger. `#[non_exhaustive]`: outside the crate, get it from [`MemoryLedger::memory_stats`] or
/// `Context::memory_stats`; it cannot be built with a literal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct MemoryStats {
    /// The current profile.
    pub profile: MemoryProfile,
    /// The current pressure level.
    pub pressure: MemoryPressure,
    /// All live caches, in slot order.
    pub caches: Vec<CacheStats>,
    /// All kinds, in the order of [`CacheKind::ALL`].
    pub kinds: Vec<KindStats>,
    /// The number of caches dropped without unregistering that a sweep has found (accumulated; a sign of a bug in the
    /// cache owner).
    pub caches_orphaned: u64,
    /// How many times an invalid handle was used (another ledger or an old generation; accumulated).
    pub invalid_handle_uses: u64,
    /// The number of frames that the renderer of the engine drew directly because it could not get the retained target
    /// `R` (the hard limit or the `GpuLayer` quota refused, even after evicting and asking again; ADR 0017, decision
    /// 12.3, step 3). Accumulated over every renderer attached to this ledger.
    pub direct_no_budget_frames: u64,
}

impl MemoryStats {
    /// The numbers of the cache `(name, instance)` if it is alive.
    pub fn cache(&self, name: &str, instance: u64) -> Option<&CacheStats> {
        self.caches
            .iter()
            .find(|c| c.name == name && c.instance == instance)
    }

    /// The numbers of the kind `kind`.
    pub fn kind(&self, kind: CacheKind) -> Option<&KindStats> {
        self.kinds.iter().find(|k| k.kind == kind)
    }
}

/// Một cache sống trong sổ.
#[derive(Debug)]
struct Entry {
    name: &'static str,
    instance: u64,
    kind: CacheKind,
    weight: u32,
    min_bytes: u64,
    alive: Weak<()>,
    held: u64,
    quota: u64,
    entries: u64,
    reserve_denied: u64,
    over_quota_reports: u64,
}

/// Một slot: thế hệ tăng mỗi lần slot được giải phóng.
#[derive(Debug, Default)]
struct Slot {
    generation: u32,
    entry: Option<Entry>,
}

/// Trạng thái theo loại.
#[derive(Debug, Clone, Copy, Default)]
struct KindState {
    limit: Option<u64>,
    held: u64,
    caches: usize,
    floors_unmet: bool,
}

/// Toàn bộ trạng thái của một sổ.
#[derive(Debug)]
struct State {
    id: u64,
    profile: MemoryProfile,
    pressure: MemoryPressure,
    slots: Vec<Slot>,
    free: Vec<u32>,
    kinds: [KindState; KIND_COUNT],
    caches_orphaned: u64,
    invalid_handle_uses: u64,
    direct_no_budget_frames: u64,
}

impl State {
    fn new(profile: MemoryProfile) -> Self {
        let mut state = Self {
            id: NEXT_LEDGER_ID.fetch_add(1, Ordering::Relaxed),
            profile,
            pressure: MemoryPressure::Normal,
            slots: Vec::new(),
            free: Vec::new(),
            kinds: [KindState::default(); KIND_COUNT],
            caches_orphaned: 0,
            invalid_handle_uses: 0,
            direct_no_budget_frames: 0,
        };
        state.apply_limits();
        state
    }

    /// Chỉ số slot của `cache` nếu handle thuộc sổ này, đúng thế hệ và còn sống. O(1).
    fn index(&self, cache: &CacheHandle) -> Option<usize> {
        let index = cache.slot as usize;
        let slot = self.slots.get(index)?;
        (cache.ledger == self.id && slot.generation == cache.generation && slot.entry.is_some())
            .then_some(index)
    }

    /// Như `index` nhưng đếm một lần dùng sai khi không hợp lệ.
    fn checked(&mut self, cache: &CacheHandle) -> Option<usize> {
        let index = self.index(cache);
        if index.is_none() {
            self.invalid_handle_uses += 1;
        }
        index
    }

    fn register(&mut self, desc: CacheDesc) -> Result<CacheHandle, CacheError> {
        // Cache bị drop mà chưa hủy không được chặn đăng ký lại cùng tên.
        self.sweep();
        let taken = self
            .slots
            .iter()
            .filter_map(|s| s.entry.as_ref())
            .any(|e| e.name == desc.name && e.instance == desc.instance);
        if taken {
            return Err(CacheError::DuplicateName {
                name: desc.name,
                instance: desc.instance,
            });
        }
        let alive = Arc::new(());
        let entry = Entry {
            name: desc.name,
            instance: desc.instance,
            kind: desc.kind,
            weight: desc.weight.max(1),
            min_bytes: desc.min_bytes,
            alive: Arc::downgrade(&alive),
            held: 0,
            quota: 0,
            entries: 0,
            reserve_denied: 0,
            over_quota_reports: 0,
        };
        let slot = match self.free.pop() {
            Some(slot) => slot,
            None => {
                self.slots.push(Slot::default());
                u32::try_from(self.slots.len() - 1).expect("số slot vừa u32")
            }
        };
        let target = &mut self.slots[slot as usize];
        target.entry = Some(entry);
        let generation = target.generation;
        self.kinds[desc.kind.index()].caches += 1;
        self.recompute(desc.kind);
        Ok(CacheHandle {
            ledger: self.id,
            slot,
            generation,
            _alive: alive,
        })
    }

    /// Gỡ slot `index` (đang sống): trả byte về loại, tăng thế hệ, chia lại hạn mức.
    fn remove(&mut self, index: usize) {
        let slot = &mut self.slots[index];
        let Some(entry) = slot.entry.take() else {
            return;
        };
        slot.generation = slot.generation.wrapping_add(1);
        let kind = &mut self.kinds[entry.kind.index()];
        kind.held = kind.held.saturating_sub(entry.held);
        kind.caches -= 1;
        self.free
            .push(u32::try_from(index).expect("số slot vừa u32"));
        self.recompute(entry.kind);
    }

    fn unregister(&mut self, cache: &CacheHandle) {
        if let Some(index) = self.checked(cache) {
            self.remove(index);
        }
    }

    /// Gỡ mọi cache có handle đã bị drop. Trả số cache đã gỡ. O(số slot).
    fn sweep(&mut self) -> usize {
        let mut removed = 0;
        for index in 0..self.slots.len() {
            let orphan = self.slots[index]
                .entry
                .as_ref()
                .is_some_and(|e| e.alive.strong_count() == 0);
            if orphan {
                self.remove(index);
                removed += 1;
            }
        }
        self.caches_orphaned += removed as u64;
        removed
    }

    /// Đổi sàn hạn mức và chia lại hạn mức trong loại (API nội bộ cho cache của engine, QĐ-12.2: `R` khai
    /// `min_bytes = bytes(R)`).
    fn set_min_bytes(&mut self, cache: &CacheHandle, bytes: u64) {
        if let Some(index) = self.checked(cache)
            && let Some(entry) = self.slots[index].entry.as_mut()
            && entry.min_bytes != bytes
        {
            entry.min_bytes = bytes;
            let kind = entry.kind;
            self.recompute(kind);
        }
    }

    fn set_weight(&mut self, cache: &CacheHandle, weight: u32) {
        if let Some(index) = self.checked(cache)
            && let Some(entry) = self.slots[index].entry.as_mut()
        {
            entry.weight = weight.max(1);
            let kind = entry.kind;
            self.recompute(kind);
        }
    }

    /// Phần thiếu (I1) nếu cache ở ô `index` cộng thêm `bytes`: 0 thì được cấp. `None` nếu ô không có
    /// cache. Không đổi gì: một phép tính duy nhất cho [`State::try_reserve`] và
    /// [`State::would_grant`].
    fn shortfall_at(&self, index: usize, bytes: u64) -> Option<u128> {
        let entry = self.slots[index].entry.as_ref()?;
        let kind = &self.kinds[entry.kind.index()];
        let Some(limit) = kind.limit else {
            return Some(0);
        };
        let over = |held: u64, cap: u64| {
            (u128::from(held) + u128::from(bytes)).saturating_sub(u128::from(cap))
        };
        Some(over(entry.held, entry.quota).max(over(kind.held, limit)))
    }

    /// Kiểm (I1) và cộng byte nếu được. O(1), không cấp phát.
    fn try_reserve(&mut self, cache: &CacheHandle, bytes: u64) -> Reservation {
        let Some(index) = self.checked(cache) else {
            return Reservation::Denied { shortfall: bytes };
        };
        let Some(shortfall) = self.shortfall_at(index, bytes) else {
            return Reservation::Denied { shortfall: bytes };
        };
        let Some(entry) = self.slots[index].entry.as_mut() else {
            return Reservation::Denied { shortfall: bytes };
        };
        if shortfall > 0 {
            entry.reserve_denied += 1;
            return Reservation::Denied {
                shortfall: u64::try_from(shortfall).unwrap_or(u64::MAX),
            };
        }
        entry.held = entry.held.saturating_add(bytes);
        let kind = &mut self.kinds[entry.kind.index()];
        kind.held = kind.held.saturating_add(bytes);
        Reservation::Granted
    }

    /// `try_reserve(cache, bytes)` lúc này có cấp không. Không đổi gì, không đếm (kể cả
    /// `reserve_denied` và `invalid_handle_uses`). Handle không hợp lệ ⇒ `false`.
    // Người gọi duy nhất là sổ tài nguyên, chưa nối ngoài test tới kho texture.
    #[cfg_attr(not(test), allow(dead_code))]
    fn would_grant(&self, cache: &CacheHandle, bytes: u64) -> bool {
        self.index(cache)
            .and_then(|index| self.shortfall_at(index, bytes))
            == Some(0)
    }

    fn release(&mut self, cache: &CacheHandle, bytes: u64) {
        if let Some(index) = self.checked(cache)
            && let Some(entry) = self.slots[index].entry.as_mut()
        {
            let returned = bytes.min(entry.held);
            entry.held -= returned;
            let kind = &mut self.kinds[entry.kind.index()];
            kind.held = kind.held.saturating_sub(returned);
        }
    }

    fn report(&mut self, cache: &CacheHandle, bytes: u64, entries: u64) {
        if let Some(index) = self.checked(cache)
            && let Some(entry) = self.slots[index].entry.as_mut()
        {
            let kind = &mut self.kinds[entry.kind.index()];
            kind.held = kind.held.saturating_sub(entry.held).saturating_add(bytes);
            entry.held = bytes;
            entry.entries = entries;
            if bytes > entry.quota {
                entry.over_quota_reports += 1;
            }
        }
    }

    fn quota(&self, cache: &CacheHandle) -> u64 {
        self.index(cache)
            .and_then(|i| self.slots[i].entry.as_ref())
            .map_or(0, |e| e.quota)
    }

    /// Đặt lại `L_k` của mọi loại theo hồ sơ và áp lực hiện tại, rồi chia lại hạn mức.
    fn apply_limits(&mut self) {
        for kind in CacheKind::ALL {
            self.kinds[kind.index()].limit = limit_for(kind, self.profile, self.pressure);
            self.recompute(kind);
        }
    }

    /// Chia `L_k` cho các cache sống của `kind` theo QĐ-12.2 (số nguyên, trung gian `u128`).
    /// O(số slot).
    fn recompute(&mut self, kind: CacheKind) {
        let k = kind.index();
        let Some(limit) = self.kinds[k].limit else {
            self.kinds[k].floors_unmet = false;
            for entry in self.slots.iter_mut().filter_map(|s| s.entry.as_mut()) {
                if entry.kind == kind {
                    entry.quota = u64::MAX;
                }
            }
            return;
        };
        let (mut floors, mut weights) = (0_u128, 0_u128);
        for entry in self.slots.iter().filter_map(|s| s.entry.as_ref()) {
            if entry.kind == kind {
                floors += u128::from(entry.min_bytes);
                weights += u128::from(entry.weight);
            }
        }
        let limit = u128::from(limit);
        let unmet = floors > limit;
        self.kinds[k].floors_unmet = unmet;
        for entry in self.slots.iter_mut().filter_map(|s| s.entry.as_mut()) {
            if entry.kind != kind {
                continue;
            }
            let quota = if unmet {
                limit * u128::from(entry.min_bytes) / floors
            } else {
                u128::from(entry.min_bytes)
                    + (limit - floors) * u128::from(entry.weight) / weights.max(1)
            };
            // q_i ≤ L_k ≤ u64::MAX.
            entry.quota = u64::try_from(quota).unwrap_or(u64::MAX);
        }
    }

    fn stats(&self) -> MemoryStats {
        MemoryStats {
            profile: self.profile,
            pressure: self.pressure,
            caches: self
                .slots
                .iter()
                .filter_map(|s| s.entry.as_ref())
                .map(|e| CacheStats {
                    name: e.name,
                    instance: e.instance,
                    kind: e.kind,
                    weight: e.weight,
                    min_bytes: e.min_bytes,
                    held: e.held,
                    quota: e.quota,
                    entries: e.entries,
                    reserve_denied: e.reserve_denied,
                    over_quota_reports: e.over_quota_reports,
                })
                .collect(),
            kinds: CacheKind::ALL
                .iter()
                .map(|&kind| {
                    let state = self.kinds[kind.index()];
                    KindStats {
                        kind,
                        limit: state.limit,
                        held: state.held,
                        caches: state.caches,
                        floors_unmet: state.floors_unmet,
                    }
                })
                .collect(),
            caches_orphaned: self.caches_orphaned,
            invalid_handle_uses: self.invalid_handle_uses,
            direct_no_budget_frames: self.direct_no_budget_frames,
        }
    }
}

/// The ledger of cache memory (ADR 0017, decision 12). In the window and headless paths each runner keeps one ledger
/// and passes it to `Context` (the text cache and the viewport pool of the engine register in that same ledger); an
/// `OffscreenRenderer` used on its own keeps its own ledger with the default profile. Build one by hand
/// ([`MemoryLedger::new`]) for tests or for a fake host of the UI.
///
/// Cost: [`try_reserve`](Self::try_reserve), [`release`](Self::release), [`report_cache`](Self::report_cache) and
/// [`cache_quota`](Self::cache_quota) are O(1) and do not allocate. Registering, unregistering, changing a weight, the
/// profile or the pressure splits the quota again, O(number of caches).
///
/// Deterministic: it does not depend on time or on memory addresses.
pub struct MemoryLedger {
    shared: Arc<Mutex<State>>,
}

impl fmt::Debug for MemoryLedger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.state();
        f.debug_struct("MemoryLedger")
            .field("profile", &state.profile)
            .field("pressure", &state.pressure)
            .field(
                "caches",
                &state.slots.iter().filter(|s| s.entry.is_some()).count(),
            )
            .finish_non_exhaustive()
    }
}

impl Default for MemoryLedger {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryLedger {
    /// An empty ledger with the profile [`MemoryProfile::Balanced`] and the pressure [`MemoryPressure::Normal`].
    pub fn new() -> Self {
        Self::with_profile(MemoryProfile::default())
    }

    /// An empty ledger with the profile `profile`.
    pub fn with_profile(profile: MemoryProfile) -> Self {
        Self {
            shared: Arc::new(Mutex::new(State::new(profile))),
        }
    }

    /// Một tay cầm khác tới CÙNG sổ (cache của engine giữ để tự đặt trước/trả byte).
    pub(crate) fn share(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Registers a cache. If a live cache already has the same `(name, instance)`, the result is
    /// `Err(CacheError::DuplicateName)`; if the name starts with `"pavo."` (reserved for the caches of the engine, even
    /// when that cache is not registered), it is `Err(CacheError::ReservedName)`. A new cache lowers the quotas of the
    /// caches of the same kind at once (decision 12.2); a cache that holds more than its new quota is refused
    /// reservations until it has gone below the quota by itself.
    ///
    /// ```
    /// use pavo_engine::memory::{CacheDesc, CacheError, CacheKind, MemoryLedger};
    ///
    /// let mut ledger = MemoryLedger::new();
    /// let a = ledger.register_cache(CacheDesc::new("tab", CacheKind::UiLayout)).unwrap();
    /// assert!(matches!(
    ///     ledger.register_cache(CacheDesc::new("tab", CacheKind::UiLayout)),
    ///     Err(CacheError::DuplicateName { name: "tab", instance: 0 })
    /// ));
    /// assert!(matches!(
    ///     ledger.register_cache(CacheDesc::new("pavo.viewport_pool", CacheKind::GpuLayer)),
    ///     Err(CacheError::ReservedName { name: "pavo.viewport_pool" })
    /// ));
    /// let b = ledger
    ///     .register_cache(CacheDesc::new("tab", CacheKind::UiLayout).with_instance(1))
    ///     .unwrap();
    /// assert_eq!(ledger.cache_quota(&a), 4 << 20); // 8 MiB split in two
    /// ledger.unregister_cache(b).unwrap();
    /// assert_eq!(ledger.cache_quota(&a), 8 << 20);
    /// # ledger.unregister_cache(a).unwrap();
    /// ```
    pub fn register_cache(&mut self, desc: CacheDesc) -> Result<CacheHandle, CacheError> {
        // Cache của engine đăng ký qua `CacheLink::register`, không qua đây.
        if desc.name.starts_with(ENGINE_PREFIX) {
            return Err(CacheError::ReservedName { name: desc.name });
        }
        self.state().register(desc)
    }

    /// Unregisters a cache (consumes the handle): its bytes go back to the kind at once and the quota of the kind is
    /// split again.
    ///
    /// If the handle is not valid in this ledger (from another ledger, or of an old generation), nothing changes,
    /// [`MemoryStats::invalid_handle_uses`] increases, and the SAME handle comes back in `Err`: the cache stays
    /// registered in its own ledger (the owner can unregister it there later). Dropping the returned handle is like
    /// dropping any handle: its own ledger finds it at the next [`MemoryLedger::sweep_orphans`].
    ///
    /// ```
    /// use pavo_engine::memory::{CacheDesc, CacheKind, MemoryLedger};
    ///
    /// let mut mine = MemoryLedger::new();
    /// let mut other = MemoryLedger::new();
    /// let cache = other.register_cache(CacheDesc::new("rows", CacheKind::Other)).unwrap();
    /// let cache = mine.unregister_cache(cache).unwrap_err(); // wrong ledger: the handle comes back
    /// assert_eq!(other.sweep_orphans(), 0);
    /// other.unregister_cache(cache).unwrap();
    /// ```
    pub fn unregister_cache(&mut self, cache: CacheHandle) -> Result<(), CacheHandle> {
        let mut state = self.state();
        match state.checked(&cache) {
            Some(index) => {
                state.remove(index);
                Ok(())
            }
            None => Err(cache),
        }
    }

    /// Changes the weight (0 becomes 1) and splits the quota of the kind again.
    pub fn set_cache_weight(&mut self, cache: &CacheHandle, weight: u32) {
        self.state().set_weight(cache, weight);
    }

    /// Reserves `bytes` bytes for `cache`; call it BEFORE you increase the memory you keep. `Granted` when `held +
    /// bytes ≤ quota` AND the total of the kind `H_k + bytes ≤ L_k` (a kind without a limit is always `Granted`);
    /// otherwise `Denied { shortfall }`, which changes nothing and increases [`CacheStats::reserve_denied`]. An invalid
    /// handle gives `Denied { shortfall: bytes }` and increases [`MemoryStats::invalid_handle_uses`]. It does not
    /// panic.
    ///
    /// Bytes that are reserved but not used yet still count as held: a cache owner may reserve in blocks.
    pub fn try_reserve(&mut self, cache: &CacheHandle, bytes: u64) -> Reservation {
        self.state().try_reserve(cache, bytes)
    }

    /// Gives back `bytes` bytes (after evicting or shrinking); at most what is held.
    pub fn release(&mut self, cache: &CacheHandle, bytes: u64) {
        self.state().release(cache, bytes);
    }

    /// Corrects the ledger with the real numbers: what `cache` holds becomes `bytes`, and its number of entries becomes
    /// `entries`. Above the quota, [`CacheStats::over_quota_reports`] increases (the error of the estimate made when
    /// reserving; decision 12.4, I3).
    pub fn report_cache(&mut self, cache: &CacheHandle, bytes: u64, entries: u64) {
        self.state().report(cache, bytes, entries);
    }

    /// The current quota `q_i` of `cache`; `u64::MAX` for a kind without a limit, 0 for an invalid handle.
    pub fn cache_quota(&self, cache: &CacheHandle) -> u64 {
        self.state().quota(cache)
    }

    /// The current profile.
    pub fn memory_profile(&self) -> MemoryProfile {
        self.state().profile
    }

    /// Changes the profile, with effect in the ledger at once: the limits of the kinds and the quota of each cache are
    /// computed again. When a limit goes down, the excess `H_k − L_k` is no larger than the reduction and does not grow
    /// (decision 12.4, I2) until the cache owners evict.
    pub fn set_memory_profile(&mut self, profile: MemoryProfile) {
        let mut state = self.state();
        if state.profile != profile {
            state.profile = profile;
            state.apply_limits();
        }
    }

    /// The current pressure level.
    pub fn memory_pressure(&self) -> MemoryPressure {
        self.state().pressure
    }

    /// Changes the pressure level, with effect at once like [`set_memory_profile`](Self::set_memory_profile). The
    /// runner of the engine calls it when the window is covered or minimized; a fake host of the UI calls it by hand.
    pub fn set_memory_pressure(&mut self, pressure: MemoryPressure) {
        let mut state = self.state();
        if state.pressure != pressure {
            state.pressure = pressure;
            state.apply_limits();
        }
    }

    /// The current limit `L_k` of the kind `kind`; `None` means no limit.
    pub fn kind_limit(&self, kind: CacheKind) -> Option<u64> {
        self.state().kinds[kind.index()].limit
    }

    /// Removes every cache whose handle was dropped without unregistering (as if it were unregistered) and returns how
    /// many were removed. The runner of the engine calls it each time before it sends an event.
    pub fn sweep_orphans(&mut self) -> usize {
        self.state().sweep()
    }

    /// A snapshot of the numbers (it allocates; do not use it on a hot path).
    pub fn memory_stats(&self) -> MemoryStats {
        self.state().stats()
    }
}

/// Liên kết của một cache CỦA ENGINE với sổ: giữ một tay cầm tới sổ và handle; drop thì hủy đăng
/// ký (không bị tính là mồ côi).
pub(crate) struct CacheLink {
    ledger: MemoryLedger,
    handle: Option<CacheHandle>,
}

impl CacheLink {
    /// Đăng ký `desc` vào `ledger`.
    pub(crate) fn register(ledger: &MemoryLedger, desc: CacheDesc) -> Result<Self, CacheError> {
        let ledger = ledger.share();
        let handle = ledger.state().register(desc)?;
        Ok(Self {
            ledger,
            handle: Some(handle),
        })
    }

    fn with<T>(&self, default: T, f: impl FnOnce(&mut State, &CacheHandle) -> T) -> T {
        match &self.handle {
            Some(handle) => f(&mut self.ledger.state(), handle),
            None => default,
        }
    }

    pub(crate) fn try_reserve(&self, bytes: u64) -> Reservation {
        self.with(Reservation::Denied { shortfall: bytes }, |s, h| {
            s.try_reserve(h, bytes)
        })
    }

    /// [`try_reserve`](Self::try_reserve)`(bytes)` lúc này có cấp không, bằng **cùng** phép tính
    /// (hạn mức của cache và trần của loại), không đổi gì và không đếm. Liên kết đã huỷ ⇒ `false`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn would_grant(&self, bytes: u64) -> bool {
        match &self.handle {
            Some(handle) => self.ledger.state().would_grant(handle, bytes),
            None => false,
        }
    }

    pub(crate) fn release(&self, bytes: u64) {
        if bytes > 0 {
            self.with((), |s, h| s.release(h, bytes));
        }
    }

    pub(crate) fn report(&self, bytes: u64, entries: u64) {
        self.with((), |s, h| s.report(h, bytes, entries));
    }

    pub(crate) fn quota(&self) -> u64 {
        self.with(0, |s, h| s.quota(h))
    }

    /// Đổi sàn hạn mức của cache (chia lại hạn mức trong loại).
    pub(crate) fn set_min_bytes(&self, bytes: u64) {
        self.with((), |s, h| s.set_min_bytes(h, bytes));
    }

    /// Đếm một khung đi đường vẽ thẳng vì không cấp được `R` ([`MemoryStats::direct_no_budget_frames`]).
    pub(crate) fn note_direct_no_budget(&self) {
        self.with((), |s, _| {
            s.direct_no_budget_frames = s.direct_no_budget_frames.saturating_add(1);
        });
    }

    /// Byte đang giữ theo sổ (chỉ test).
    #[cfg(test)]
    pub(crate) fn held(&self) -> u64 {
        self.with(0, |s, h| {
            s.index(h)
                .and_then(|i| s.slots[i].entry.as_ref())
                .map_or(0, |e| e.held)
        })
    }

    /// Ép hạn mức của cache và trần của loại nó (chỉ test; giữ tới lần chia hạn mức kế tiếp). Trần 0 từ chối mọi lần đặt
    /// trước mà không đổi hạn mức.
    #[cfg(test)]
    pub(crate) fn force_quota(&self, quota: u64, kind_limit: u64) {
        self.with((), |s, h| {
            if let Some(i) = s.index(h)
                && let Some(entry) = s.slots[i].entry.as_mut()
            {
                entry.quota = quota;
                s.kinds[entry.kind.index()].limit = Some(kind_limit);
            }
        });
    }
}

impl Drop for CacheLink {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            self.ledger.state().unregister(&handle);
        }
    }
}

#[cfg(test)]
mod tests;
