//! Measures the WebKit cache and persistent site files separately. The WebView thread
//! decides which measured site is idle; WebKit owns clearing its HTTP cache.

use std::{fs, io, path::Path, time::SystemTime};

/// Soft allocation target across this desktop profile's providers.
pub(crate) const TARGET_BYTES: u64 = 256 * 1024 * 1024;
const LAST_PLAYED: &str = ".papo-last-played";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Usage {
    pub(crate) cache_bytes: u64,
    pub(crate) persistent_bytes: u64,
}

#[cfg(any(target_os = "linux", test))]
impl Usage {
    pub(crate) fn total(self) -> u64 {
        self.cache_bytes.saturating_add(self.persistent_bytes)
    }
}

#[derive(Default)]
pub(crate) struct Inventory {
    pub(crate) usage: Usage,
    /// Nonempty caches, oldest playback first. Settings reads do not touch this order.
    sites: Vec<(SystemTime, String)>,
}

#[cfg(any(target_os = "linux", test))]
impl Inventory {
    pub(super) fn candidate(
        &self,
        target_bytes: u64,
        eligible: impl Fn(&str) -> bool,
    ) -> Option<&str> {
        if self.usage.total() <= target_bytes {
            return None;
        }
        self.sites
            .iter()
            .map(|(_, site)| site.as_str())
            .find(|site| eligible(site))
    }
}

#[cfg(any(target_os = "linux", test))]
pub(super) fn played(root: &Path, site: &str) -> io::Result<()> {
    let marker = root.join(site).join(LAST_PLAYED);
    match fs::File::create_new(&marker) {
        Ok(_) => Ok(()),
        Err(error)
            if error.kind() == io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(&marker)?.is_file() =>
        {
            fs::File::open(marker)?.set_modified(SystemTime::now())
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn measure(root: &Path) -> io::Result<Inventory> {
    let mut measured = Inventory::default();
    let Some(entries) = directory(root)? else {
        return Ok(measured);
    };
    for entry in entries {
        let site = entry?;
        let Some(meta) = present(fs::symlink_metadata(site.path()))? else {
            continue;
        };
        let kind = meta.file_type();
        if !kind.is_dir() {
            if kind.is_file() {
                measured.usage.persistent_bytes =
                    measured.usage.persistent_bytes.saturating_add(bytes(&meta));
            }
            continue;
        }
        let dir = site.path();
        let mut cache_bytes = 0;
        let mut latest = meta.modified()?;
        let Some(children) = directory(&dir)? else {
            continue;
        };
        for child in children {
            let entry = child?;
            if entry.file_name() == LAST_PLAYED
                && let Some(marker) = present(fs::symlink_metadata(entry.path()))?
                && marker.is_file()
            {
                latest = marker.modified()?;
            }
            let amount = allocated(&entry.path())?;
            if entry.file_name() == "cache" {
                cache_bytes = amount;
            } else {
                measured.usage.persistent_bytes =
                    measured.usage.persistent_bytes.saturating_add(amount);
            }
        }
        measured.usage.cache_bytes = measured.usage.cache_bytes.saturating_add(cache_bytes);
        if cache_bytes != 0
            && let Some(site) = site.file_name().to_str()
            && papo_sdk_ui::PlayerProvider::from_key(site).is_some()
        {
            measured.sites.push((latest, site.to_owned()));
        }
    }
    measured.sites.sort_unstable();
    Ok(measured)
}

fn directory(root: &Path) -> io::Result<Option<fs::ReadDir>> {
    if present(fs::symlink_metadata(root))?.is_some_and(|entry| entry.is_dir()) {
        return present(fs::read_dir(root));
    }
    Ok(None)
}

/// WebKit can rotate cache files while the inventory visits them.
fn present<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn allocated(root: &Path) -> io::Result<u64> {
    let mut pending = vec![root.to_owned()];
    let mut size: u64 = 0;
    while let Some(path) = pending.pop() {
        let Some(meta) = present(fs::symlink_metadata(&path))? else {
            continue;
        };
        if meta.is_file() {
            size = size.saturating_add(bytes(&meta));
        } else if meta.is_dir()
            && let Some(children) = present(fs::read_dir(path))?
        {
            for child in children {
                pending.push(child?.path());
            }
        }
    }
    Ok(size)
}

#[cfg(unix)]
fn bytes(meta: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.blocks().saturating_mul(512)
}
#[cfg(not(unix))]
fn bytes(meta: &fs::Metadata) -> u64 {
    meta.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn measures_protected_data_and_picks_an_idle_provider_by_persisted_play_order() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            measure(&dir.path().join("unused")).unwrap().usage,
            Usage::default()
        );
        for (i, site) in ["spotify", "youtube", "tiktok"].into_iter().enumerate() {
            let path = dir.path().join(site);
            fs::create_dir_all(path.join("cache")).unwrap();
            fs::write(path.join("cache/net"), [1; 4096]).unwrap();
            fs::write(path.join("cookies.sqlite"), [2; 4096]).unwrap();
            played(dir.path(), site).unwrap();
            fs::File::open(path.join(LAST_PLAYED))
                .unwrap()
                .set_modified(UNIX_EPOCH + Duration::from_secs(i as u64 + 1))
                .unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path(), dir.path().join("youtube/cache/loop")).unwrap();
        let measured = measure(dir.path()).unwrap();
        assert!(measured.usage.cache_bytes >= 3 * 4096);
        assert!(measured.usage.persistent_bytes >= 3 * 4096);
        assert_eq!(
            measured.candidate(1, |site| site != "spotify"),
            Some("youtube")
        );
        assert_eq!(measured.candidate(measured.usage.total(), |_| true), None);
        assert_eq!(measured.candidate(1, |_| false), None, "all sites playing");
    }

    #[test]
    fn origin_data_alone_exceeds_the_target_without_becoming_an_eviction_candidate() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("youtube/data");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("identity"), [17; 8192]).unwrap();
        let inventory = measure(dir.path()).unwrap();
        assert!(inventory.usage.persistent_bytes > 1);
        assert_eq!(inventory.usage.cache_bytes, 0);
        assert_eq!(inventory.candidate(1, |_| true), None);
    }
}
