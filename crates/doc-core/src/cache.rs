use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

use crate::error::{DocError, DocResult};

/// Default frame cache budget: 150 MiB.
pub const DEFAULT_FRAME_CACHE_BYTES: usize = 150 * 1024 * 1024;

/// Trait for measuring cached entry memory footprint accurately.
pub trait ByteSized {
    fn byte_len(&self) -> usize;
}

impl ByteSized for bytes::Bytes {
    fn byte_len(&self) -> usize {
        self.len()
    }
}

impl ByteSized for Vec<u8> {
    fn byte_len(&self) -> usize {
        self.len()
    }
}

impl ByteSized for crate::model::RenderedFrame {
    fn byte_len(&self) -> usize {
        self.data.len()
    }
}

/// Byte-bounded LRU cache ensuring decoded frames stay strictly under a memory ceiling.
#[derive(Debug)]
pub struct ByteLruCache<K, V> {
    max_bytes: usize,
    current_bytes: usize,
    entries: HashMap<K, (V, usize)>,
    order: VecDeque<K>,
}

impl<K, V> ByteLruCache<K, V>
where
    K: Eq + Hash + Clone,
    V: ByteSized + Clone,
{
    #[must_use]
    pub fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            current_bytes: 0,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    #[must_use]
    pub const fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    #[must_use]
    pub const fn current_bytes(&self) -> usize {
        self.current_bytes
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&mut self, key: &K) -> Option<V> {
        let value = self.entries.get(key).map(|(v, _)| v.clone())?;
        self.touch(key);
        Some(value)
    }

    pub fn insert(&mut self, key: K, value: V) -> DocResult<()> {
        let entry_bytes = value.byte_len();
        if entry_bytes > self.max_bytes {
            return Err(DocError::CacheEntryTooLarge {
                entry_bytes,
                max_bytes: self.max_bytes,
            });
        }

        if let Some((_, old_bytes)) = self.entries.remove(&key) {
            self.current_bytes = self.current_bytes.saturating_sub(old_bytes);
            self.order.retain(|k| k != &key);
        }

        while self.current_bytes.saturating_add(entry_bytes) > self.max_bytes {
            let Some(oldest_key) = self.order.pop_front() else {
                break;
            };
            if let Some((_, evicted_bytes)) = self.entries.remove(&oldest_key) {
                self.current_bytes = self.current_bytes.saturating_sub(evicted_bytes);
            }
        }

        self.current_bytes = self.current_bytes.saturating_add(entry_bytes);
        self.entries.insert(key.clone(), (value, entry_bytes));
        self.order.push_back(key);
        Ok(())
    }

    /// Evict entries not matching `keep_predicate` (e.g. outside `viewport ± 2` pages).
    pub fn retain_by_key<F>(&mut self, mut keep_predicate: F)
    where
        F: FnMut(&K) -> bool,
    {
        let keys_to_remove: Vec<K> = self
            .entries
            .keys()
            .filter(|k| !keep_predicate(k))
            .cloned()
            .collect();

        for key in keys_to_remove {
            if let Some((_, bytes)) = self.entries.remove(&key) {
                self.current_bytes = self.current_bytes.saturating_sub(bytes);
            }
            self.order.retain(|k| k != &key);
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.current_bytes = 0;
    }

    fn touch(&mut self, key: &K) {
        self.order.retain(|k| k != key);
        self.order.push_back(key.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_lru_to_respect_byte_budget() -> Result<(), Box<dyn std::error::Error>> {
        let mut cache = ByteLruCache::new(100);
        cache.insert("p1", vec![1u8; 40])?;
        cache.insert("p2", vec![2u8; 40])?;
        // Touch p1 so p2 becomes least-recently-used.
        let _ = cache.get(&"p1");
        cache.insert("p3", vec![3u8; 40])?;

        assert!(cache.current_bytes() <= 100);
        assert!(cache.get(&"p2").is_none());
        assert!(cache.get(&"p1").is_some());
        assert!(cache.get(&"p3").is_some());
        Ok(())
    }

    #[test]
    fn rejects_single_entry_larger_than_budget() {
        let mut cache: ByteLruCache<&str, Vec<u8>> = ByteLruCache::new(64);
        let res = cache.insert("huge", vec![0u8; 128]);
        assert!(matches!(res, Err(DocError::CacheEntryTooLarge { .. })));
    }

    #[test]
    fn viewport_retention_evicts_distant_pages() -> Result<(), Box<dyn std::error::Error>> {
        let mut cache = ByteLruCache::new(1024);
        for page in 0usize..10 {
            cache.insert(page, vec![0u8; 50])?;
        }
        let center = 5usize;
        cache.retain_by_key(|page| page.abs_diff(center) <= 2);
        assert_eq!(cache.len(), 5);
        assert!(cache.get(&0).is_none());
        assert!(cache.get(&5).is_some());
        assert_eq!(cache.current_bytes(), 250);
        Ok(())
    }
}
