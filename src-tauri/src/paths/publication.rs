//! A manifest is durable before the first exclusive publication. Keep the
//! private copies until the queue and library have committed together.
use super::{collect_files, numbered, publish_exclusive};
use crate::library::{matches_hash, sample_hash};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, ErrorKind, Write},
    path::{Component, Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
struct Entry {
    file: PathBuf,
    target: PathBuf,
    digest: String,
}

fn invalid() -> io::Error {
    ErrorKind::InvalidData.into()
}
fn marker(dir: &Path) -> io::Result<PathBuf> {
    Ok(dir.parent().ok_or_else(invalid)?.join("publication.json"))
}
fn safe(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    let mut dir = root.to_owned();
    if relative.as_os_str().is_empty() {
        return Err(invalid());
    }
    for part in relative.components() {
        let Component::Normal(name) = part else {
            return Err(invalid());
        };
        if name.to_string_lossy().contains(':') {
            return Err(invalid());
        }
        dir.push(name);
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.is_symlink() => return Err(invalid()),
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(dir)
}
/// Reuse the digests computed before publication. Match by final path because
/// the pipeline can change the order of auxiliary files.
pub(crate) fn fingerprints(dir: &Path, root: &Path, outputs: &[PathBuf]) -> Option<Vec<String>> {
    let bytes = fs::read(marker(dir).ok()?).ok()?;
    let entries: Vec<Entry> = serde_json::from_slice(&bytes).ok()?;
    let mut by_path = std::collections::HashMap::new();
    for e in entries {
        let target = safe(root, &e.target).ok()?;
        if !e.digest.starts_with("sha256:") || by_path.insert(target, e.digest).is_some() {
            return None;
        }
    }
    outputs.iter().map(|p| by_path.remove(p)).collect()
}

pub(crate) fn resume(dir: &Path, root: &Path) -> io::Result<Option<Vec<(PathBuf, PathBuf)>>> {
    let bytes = match fs::read(marker(dir)?) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let entries: Vec<Entry> = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if entries.is_empty() {
        return Err(invalid());
    }
    let mut paths: Vec<(PathBuf, PathBuf)> = Vec::new();
    for e in entries {
        let from = safe(dir, &e.file)?;
        let to = safe(root, &e.target)?;
        if !e.digest.starts_with("sha256:") || !matches_hash(&from, Some(&e.digest)) {
            return Err(invalid());
        }
        if to.try_exists()? {
            if !matches_hash(&to, Some(&e.digest)) {
                // An abandoned attempt (F10-5): someone else's file took one of its names. Undo
                // what this manifest put in place, each one already checked by hash, and number
                // the group again. The other file is never touched.
                for (_, done) in &paths {
                    let _ = fs::remove_file(done);
                }
                fs::remove_file(marker(dir)?)?;
                return Ok(None);
            }
        } else {
            fs::create_dir_all(to.parent().ok_or_else(invalid)?)?;
            publish_exclusive(&from, &to)?;
        }
        paths.push((from, to));
    }
    Ok(Some(paths))
}
pub(crate) fn publish(
    dir: &Path,
    root: &Path,
    primary: &Path,
) -> io::Result<Vec<(PathBuf, PathBuf)>> {
    if let Some(paths) = resume(dir, root)? {
        return Ok(paths);
    }
    let mut files = Vec::new();
    collect_files(dir, &mut files)?;
    let first = files
        .iter()
        .position(|f| super::same_path(f, primary))
        .ok_or_else(invalid)?;
    files.swap(0, first);
    // Spelled as the disk lists it, like the names of the files that go with it.
    let stem = files[0]
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut entries = Vec::new();
    for f in files {
        let file = f.strip_prefix(dir).map_err(|_| invalid())?.to_owned();
        let digest = sample_hash(&f).ok_or_else(invalid)?;
        entries.push(Entry {
            file,
            target: PathBuf::new(),
            digest,
        });
    }
    let record = marker(dir)?;
    'number: for n in 1..=10000 {
        let mut paths = Vec::new();
        for entry in &mut entries {
            entry.target = if n == 1 {
                entry.file.clone()
            } else {
                numbered(&entry.file, n, &stem)
            };
            let to = safe(root, &entry.target)?;
            if to.try_exists()? {
                continue 'number;
            }
            fs::create_dir_all(to.parent().ok_or_else(invalid)?)?;
            paths.push((dir.join(&entry.file), to));
        }
        let tmp = record.with_extension("new");
        let mut out = fs::File::create(&tmp)?;
        out.write_all(&serde_json::to_vec(&entries).map_err(|_| invalid())?)?;
        out.sync_all()?;
        drop(out);
        fs::rename(&tmp, &record)?;
        for (i, (from, to)) in paths.iter().enumerate() {
            if let Err(e) = publish_exclusive(from, to) {
                if e.kind() != ErrorKind::AlreadyExists {
                    return Err(e);
                }
                for (k, (_, dest)) in paths[..i].iter().enumerate() {
                    if !matches_hash(dest, Some(&entries[k].digest)) {
                        return Err(invalid());
                    }
                    fs::remove_file(dest)?;
                }
                fs::remove_file(&record)?;
                continue 'number;
            }
        }
        return Ok(paths);
    }
    Err(ErrorKind::AlreadyExists.into())
}

// After the commit, the queue deletes the job's whole folder: the staged copies, this manifest
// and any partial file (`queue::PendingDirs`, which retries a file still in use).

/// Removes what an unfinished publication of `dir` put in `root` (F10-4): only targets whose
/// hash still matches the manifest. Anything else stays.
pub(crate) fn unpublish(dir: &Path, root: &Path) {
    let Ok(bytes) = marker(dir).and_then(fs::read) else {
        return;
    };
    let Ok(entries) = serde_json::from_slice::<Vec<Entry>>(&bytes) else {
        return;
    };
    for e in entries {
        if let Ok(to) = safe(root, &e.target) {
            if e.digest.starts_with("sha256:") && matches_hash(&to, Some(&e.digest)) {
                let _ = fs::remove_file(to);
            }
        }
    }
}

#[test]
fn resume_group_after_crash_without_clobber_or_duplicate() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("work/out");
    fs::create_dir_all(&dir).unwrap();
    fs::write(root.join("a.mp4"), "original").unwrap();
    fs::write(dir.join("a.mp4"), "render").unwrap();
    fs::write(dir.join("a.pt.srt"), "subs").unwrap();
    let paths = publish(&dir, root, &dir.join("a.mp4")).unwrap();
    assert_eq!(paths[0].1, root.join("a (2).mp4"));
    let reversed = [paths[1].1.clone(), paths[0].1.clone()];
    let hashes = fingerprints(&dir, root, &reversed).unwrap();
    for (file, digest) in reversed.iter().zip(hashes) {
        assert!(matches_hash(file, Some(&digest)));
    }
    assert!(fingerprints(&dir, root, &[root.join("a.mp4")]).is_none());
    fs::remove_file(&paths[1].1).unwrap();
    assert_eq!(resume(&dir, root).unwrap().unwrap(), paths);
    assert_eq!(fs::read(root.join("a (2).pt.srt")).unwrap(), b"subs");
    fs::write(&paths[1].1, "other").unwrap();
    assert!(resume(&dir, root).is_err());
    assert_eq!(fs::read(root.join("a.mp4")).unwrap(), b"original");
    assert!(!root.join("a (3).mp4").exists());
    // Deleting the job folder keeps what was published, hard links included.
    fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    assert_eq!(fs::read(&paths[0].1).unwrap(), b"render");
    assert!(!dir.exists());
}

#[cfg(unix)]
#[test]
fn the_main_file_is_found_under_another_spelling_of_its_name() {
    // Only macOS disks respell names, so a link gives the file a second spelling here.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("work/out");
    fs::create_dir_all(&dir).unwrap();
    fs::write(root.join("Canção.mp4"), "original").unwrap();
    fs::write(dir.join("Canção.mp4"), "video").unwrap();
    fs::write(dir.join("Canção.pt.srt"), "subs").unwrap();
    let respelled = root.join("outra grafia");
    std::os::unix::fs::symlink(&dir, &respelled).unwrap();

    let paths = publish(&dir, root, &respelled.join("Canção.mp4")).unwrap();
    assert_eq!(paths[0].1, root.join("Canção (2).mp4"));
    assert_eq!(paths[1].1, root.join("Canção (2).pt.srt"));
    // A main file that is not in the folder still stops everything.
    let other = root.join("work2/out");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("b.mp4"), "video").unwrap();
    assert!(publish(&other, root, &root.join("Canção.mp4")).is_err());
}
