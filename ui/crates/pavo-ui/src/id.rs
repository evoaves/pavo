//! Stable widget identity (experimental).
//!
//! `WidgetId` is the path from the tree root to a widget: each segment (`Segment`) is an explicit key set by the user
//! (`Key`) or a position among the siblings WITHOUT a key. The reconcile rules based on it are in
//! [`crate::runtime`].

use std::collections::HashMap;
use std::fmt;
use std::hash::{BuildHasher, BuildHasherDefault, Hash, Hasher, RandomState};
use std::sync::{Arc, OnceLock};

/// Experimental: An explicit key the user gives a widget, unique within the same parent.
///
/// A clone shares the text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(Arc<str>);

impl Key {
    /// Experimental: Creates a key from any string (including empty).
    pub fn new(key: impl Into<String>) -> Self {
        Self(key.into().into())
    }

    /// Experimental: The key's content.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for Key {
    fn from(key: &str) -> Self {
        Self::new(key)
    }
}

impl From<String> for Key {
    fn from(key: String) -> Self {
        Self::new(key)
    }
}

/// Experimental: A segment of a `WidgetId` path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Segment {
    /// A widget with a key: identified by key, independent of position.
    Keyed(Key),
    /// A widget without a key: index counted among keyless siblings (keyed siblings are not counted,
    /// so reordering keyed widgets does not change keyless widgets' ids).
    Positional(usize),
}

/// Experimental: A widget's stable identity: a tree path (parent → child) of `Segment`s.
///
/// Two `WidgetId`s are equal if and only if they have the same path. A keyed segment and a positional segment never
/// collide (key `"0"` differs from position `0`).
///
/// A clone shares the path, and hashing costs the same at every depth.
#[derive(Clone, Default)]
pub struct WidgetId {
    path: Arc<[Segment]>,
    /// [`chain`] of every segment from the root, which is 0. Equal paths give equal values; the reverse does not
    /// hold, so equality compares the paths too.
    hash: u64,
}

/// The hash of a path from the hash of its parent and its last segment. The seed is random for each process, as in a
/// `HashMap`, so keys that come from outside cannot be chosen to collide.
fn chain(parent: u64, segment: &Segment) -> u64 {
    static SEED: OnceLock<RandomState> = OnceLock::new();
    SEED.get_or_init(RandomState::new)
        .hash_one((parent, segment))
}

impl PartialEq for WidgetId {
    fn eq(&self, other: &Self) -> bool {
        // Different hashes prove different paths. `Arc` compares a shared path by its address first.
        self.hash == other.hash && self.path == other.path
    }
}

impl Eq for WidgetId {}

#[cfg(test)]
thread_local! {
    /// Test: số lần một id được băm trên luồng này, tức số lần tra hay ghi một bảng theo id.
    pub(crate) static HASHED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Test: số id đã được tạo trên luồng này (chép một id có sẵn thì không tính).
    pub(crate) static MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Hash for WidgetId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        #[cfg(test)]
        HASHED.set(HASHED.get() + 1);
        state.write_u64(self.hash);
    }
}

/// Bảng theo id. Id đã giữ mã băm, từ hạt ngẫu nhiên của [`chain`], nên bảng dùng thẳng mã đó.
pub(crate) type IdMap<V> = HashMap<WidgetId, V, BuildHasherDefault<IdHasher>>;

/// Trả lại chính số mà [`WidgetId`] đưa vào.
#[derive(Debug, Clone, Default)]
pub(crate) struct IdHasher(u64);

impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write_u64(&mut self, hash: u64) {
        self.0 = hash;
    }

    /// `WidgetId` không đi qua đây.
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(byte);
        }
    }
}

impl fmt::Debug for WidgetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The stored hash is not part of the value, and differs between processes.
        f.debug_struct("WidgetId")
            .field("path", &self.path)
            .finish()
    }
}

impl WidgetId {
    /// Experimental: The root element's id (empty path).
    pub fn root() -> Self {
        Self::default()
    }

    /// Experimental: The id of the child with key `key` under this widget.
    #[must_use]
    pub fn keyed_child(&self, key: Key) -> Self {
        self.child(Segment::Keyed(key))
    }

    /// Experimental: The id of the `index`-th keyless child (counted among keyless siblings).
    #[must_use]
    pub fn positional_child(&self, index: usize) -> Self {
        self.child(Segment::Positional(index))
    }

    /// Experimental: The id of the widget with an all-key path: `from_keys(["main", "term"])` is `/@main/@term`.
    /// Used to query a widget by key path (focus, click in tests) without building step by step
    /// with [`WidgetId::keyed_child`]. An empty list gives the root's id.
    pub fn from_keys<I, K>(keys: I) -> Self
    where
        I: IntoIterator<Item = K>,
        K: Into<Key>,
    {
        keys.into_iter()
            .fold(Self::root(), |id, key| id.keyed_child(key.into()))
    }

    fn child(&self, segment: Segment) -> Self {
        #[cfg(test)]
        MADE.set(MADE.get() + 1);
        let hash = chain(self.hash, &segment);
        let path = self
            .path
            .iter()
            .cloned()
            .chain(std::iter::once(segment))
            .collect();
        Self { path, hash }
    }

    /// Experimental: The path from the root.
    pub fn path(&self) -> &[Segment] {
        &self.path
    }

    /// Experimental: The depth (root = 0).
    pub fn depth(&self) -> usize {
        self.path.len()
    }

    /// Experimental: Whether this is the root's id.
    pub fn is_root(&self) -> bool {
        self.path.is_empty()
    }

    /// Experimental: The parent's id; `None` for the root.
    pub fn parent(&self) -> Option<Self> {
        let (_, rest) = self.path.split_last()?;
        Some(Self {
            path: rest.into(),
            hash: rest.iter().fold(0, chain),
        })
    }

    /// Experimental: Whether this is a true descendant (not itself) of `ancestor`.
    pub fn is_descendant_of(&self, ancestor: &Self) -> bool {
        self.path.len() > ancestor.path.len() && self.path.starts_with(&ancestor.path)
    }
}

impl fmt::Display for WidgetId {
    /// The form `/#2/@ok`: `#n` is a position, `@key` is a key; the root is `/`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            return f.write_str("/");
        }
        for segment in self.path.iter() {
            match segment {
                Segment::Keyed(key) => write!(f, "/@{}", key.as_str())?,
                Segment::Positional(i) => write!(f, "/#{i}")?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn root_has_empty_path() {
        let root = WidgetId::root();
        assert!(root.is_root());
        assert_eq!(root.depth(), 0);
        assert_eq!(root.parent(), None);
        assert_eq!(root.to_string(), "/");
    }

    #[test]
    fn same_path_same_id_different_path_different_id() {
        let root = WidgetId::root();
        assert_eq!(root.positional_child(0), root.positional_child(0));
        assert_ne!(root.positional_child(0), root.positional_child(1));
        assert_eq!(
            root.keyed_child(Key::new("a")),
            root.keyed_child(Key::from("a"))
        );
        assert_ne!(
            root.keyed_child(Key::new("a")),
            root.keyed_child(Key::new("b"))
        );
    }

    #[test]
    fn keyed_and_positional_segments_never_collide() {
        let root = WidgetId::root();
        assert_ne!(root.keyed_child(Key::new("0")), root.positional_child(0));
    }

    #[test]
    fn id_includes_whole_path() {
        let root = WidgetId::root();
        let a = root.positional_child(0).keyed_child(Key::new("x"));
        let b = root.positional_child(1).keyed_child(Key::new("x"));
        assert_ne!(a, b);
        assert_eq!(a.depth(), 2);
    }

    #[test]
    fn parent_and_descendant() {
        let root = WidgetId::root();
        let p = root.keyed_child(Key::new("p"));
        let c = p.positional_child(3);
        assert_eq!(c.parent(), Some(p.clone()));
        assert!(c.is_descendant_of(&p));
        assert!(c.is_descendant_of(&root));
        assert!(!c.is_descendant_of(&c), "id không là hậu duệ của chính nó");
        assert!(!p.is_descendant_of(&c));
        assert!(!root.positional_child(1).is_descendant_of(&p));
    }

    #[test]
    fn display_is_readable_and_distinguishes_segments() {
        let id = WidgetId::root()
            .positional_child(2)
            .keyed_child(Key::new("ok"));
        assert_eq!(id.to_string(), "/#2/@ok");
    }

    #[test]
    fn from_keys_builds_a_fully_keyed_path() {
        let id = WidgetId::from_keys(["main", "term"]);
        assert_eq!(id.to_string(), "/@main/@term");
        assert_eq!(
            id,
            WidgetId::root()
                .keyed_child(Key::new("main"))
                .keyed_child(Key::new("term"))
        );
        assert_eq!(WidgetId::from_keys(Vec::<&str>::new()), WidgetId::root());
        assert_eq!(
            WidgetId::from_keys(vec![String::from("a")]),
            WidgetId::root().keyed_child(Key::new("a"))
        );
    }

    #[test]
    fn usable_as_hash_key() {
        let mut set = HashSet::new();
        set.insert(WidgetId::root().positional_child(0));
        assert!(set.contains(&WidgetId::root().positional_child(0)));
        assert!(!set.contains(&WidgetId::root().positional_child(1)));
    }

    #[test]
    fn cloning_an_id_shares_its_path() {
        let id = WidgetId::from_keys(["main", "list"]).positional_child(7);
        let copy = id.clone();
        assert!(std::ptr::eq(id.path().as_ptr(), copy.path().as_ptr()));
    }

    #[test]
    fn cloning_a_key_and_making_a_child_share_the_key_text() {
        let key = Key::new("main");
        assert!(std::ptr::eq(key.as_str(), key.clone().as_str()));

        let parent = WidgetId::root().keyed_child(key);
        let child = parent.positional_child(0);
        let (Segment::Keyed(a), Segment::Keyed(b)) = (&parent.path()[0], &child.path()[0]) else {
            panic!("keyed segments expected");
        };
        assert!(std::ptr::eq(a.as_str(), b.as_str()));
    }

    /// Records every byte a `Hash` implementation writes.
    #[derive(Default)]
    struct Written(Vec<u8>);

    impl Hasher for Written {
        fn finish(&self) -> u64 {
            0
        }

        fn write(&mut self, bytes: &[u8]) {
            self.0.extend_from_slice(bytes);
        }
    }

    fn written(id: &WidgetId) -> Vec<u8> {
        let mut hasher = Written::default();
        id.hash(&mut hasher);
        hasher.0
    }

    #[test]
    fn hashing_writes_one_stored_word_whatever_the_depth() {
        let mut id = WidgetId::root();
        for depth in 0..20 {
            assert_eq!(written(&id).len(), 8, "depth {depth}");
            id = id.keyed_child(Key::new("a long key, longer than eight bytes"));
        }
    }

    #[test]
    fn a_hash_collision_does_not_make_two_ids_equal() {
        let a = WidgetId::from_keys(["a"]);
        let b = WidgetId {
            path: WidgetId::from_keys(["b"]).path,
            hash: a.hash,
        };
        assert_ne!(a, b);
        assert!(!HashSet::from([a]).contains(&b));
    }

    /// The representation before paths were shared, with the same type names and derives: the reference for
    /// equality, order of keys, `Debug` and the path operations.
    mod before {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct Key(pub String);

        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub enum Segment {
            Keyed(Key),
            Positional(usize),
        }

        #[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
        pub struct WidgetId {
            pub path: Vec<Segment>,
        }
    }

    /// xorshift64*: repeatable random data without a dependency.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
        }
    }

    /// Few different segments and short paths, so equal ids and ancestors happen often.
    const KEYS: [&str; 8] = ["", "a", "b", "aa", "ab", "0", "a/@b", "ü"];

    fn random_pair(rng: &mut Rng) -> (WidgetId, before::WidgetId) {
        let mut id = WidgetId::root();
        let mut old = before::WidgetId::default();
        for _ in 0..rng.below(4) {
            if rng.below(2) == 0 {
                let key = KEYS[rng.below(KEYS.len())];
                id = id.keyed_child(Key::new(key));
                old.path
                    .push(before::Segment::Keyed(before::Key(key.into())));
            } else {
                let index = rng.below(3);
                id = id.positional_child(index);
                old.path.push(before::Segment::Positional(index));
            }
        }
        (id, old)
    }

    #[test]
    fn random_ids_behave_like_the_former_representation() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let ids: Vec<_> = (0..600).map(|_| random_pair(&mut rng)).collect();
        let set: HashSet<WidgetId> = ids.iter().map(|(id, _)| id.clone()).collect();
        let old_set: HashSet<before::WidgetId> = ids.iter().map(|(_, old)| old.clone()).collect();
        assert_eq!(set.len(), old_set.len());

        for (id, old) in &ids {
            assert_eq!(format!("{id:?}"), format!("{old:?}"));
            assert_eq!(format!("{id:#?}"), format!("{old:#?}"));
            assert_eq!(id.depth(), old.path.len());
            assert_eq!(id.is_root(), old.path.is_empty());

            // A parent is the same value as one built step by step, and hashes like it.
            let built = old.path.split_last().map(|(_, rest)| {
                rest.iter().fold(WidgetId::root(), |id, s| match s {
                    before::Segment::Keyed(k) => id.keyed_child(Key::new(k.0.as_str())),
                    before::Segment::Positional(i) => id.positional_child(*i),
                })
            });
            assert_eq!(id.parent(), built);
            if let (Some(a), Some(b)) = (id.parent(), built) {
                assert_eq!(written(&a), written(&b));
                assert!(
                    set.contains(&a)
                        == old_set.contains(&before::WidgetId {
                            path: old.path[..old.path.len() - 1].to_vec(),
                        })
                );
            }
        }

        let (mut equal, mut descendants) = (0, 0);
        for (a, old_a) in &ids {
            for (b, old_b) in &ids {
                assert_eq!(a == b, old_a == old_b, "{a} and {b}");
                if a == b {
                    equal += 1;
                    assert_eq!(written(a), written(b), "{a}");
                }
                let descends =
                    old_a.path.len() > old_b.path.len() && old_a.path.starts_with(&old_b.path);
                assert_eq!(a.is_descendant_of(b), descends, "{a} under {b}");
                descendants += usize::from(descends);
            }
        }
        assert!(equal > ids.len(), "the data has too few equal ids");
        assert!(descendants > 0, "the data has no descendants");
    }

    #[test]
    fn keys_keep_their_order_and_debug_form() {
        for a in KEYS {
            for b in KEYS {
                assert_eq!(Key::new(a).cmp(&Key::new(b)), a.cmp(b));
                assert_eq!(Key::new(a) == Key::new(b), a == b);
            }
            let old = before::Key(a.into());
            assert_eq!(format!("{:?}", Key::new(a)), format!("{old:?}"));
        }
    }
}
