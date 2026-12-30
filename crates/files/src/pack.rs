//! Files and folders as one ZIP that is written while it is read, for the shell: to be sent, not to be kept.
use crate::{
    exact as fs,
    zipx::{crc32, dos_time, prepare, Writer},
};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

/// Up to this size a file is read whole, and stored as it is when it does not get smaller.
const SMALL: u64 = 4 << 20;
/// Pictures, music and archives are as small as they get. Trying anyway would only be slow.
const PACKED: [&str; 26] =
    ["7z", "apk", "avi", "docx", "flac", "gif", "gz", "heic", "jpeg", "jpg", "m4a", "m4v", "mkv", "mov", "mp3", "mp4", "ogg", "png", "pptx", "rar", "webm", "webp", "xlsx", "xz", "zip", "zst"];

/// Every file and folder in there, with the name it has in the ZIP. Links to other places are left out, or it might never end.
fn list(path: &Path, name: String, out: &mut Vec<(PathBuf, String, u64, bool)>) -> io::Result<()> {
    let m = fs::symlink_metadata(path)?;
    if m.file_type().is_symlink() {
        return Ok(());
    }
    out.push((path.into(), name.clone(), if m.is_dir() { 0 } else { m.len() }, m.is_dir()));
    if m.is_dir() {
        let mut inside: Vec<_> = fs::read_dir(path)?.flatten().map(|e| e.file_name()).collect();
        inside.sort();
        for f in inside {
            list(&path.join(&f), format!("{name}/{}", f.to_string_lossy()), out)?;
        }
    }
    Ok(())
}
fn all(paths: &[PathBuf]) -> io::Result<Vec<(PathBuf, String, u64, bool)>> {
    let mut out = vec![];
    let mut names: Vec<String> = vec![];
    for p in paths {
        let own = p.file_name().map_or_else(|| p.to_string_lossy().trim_end_matches(['\\', ':']).to_string(), |n| n.to_string_lossy().into_owned());
        // Two from different folders may be called the same.
        let mut name = own.clone();
        let mut n = 1;
        while names.iter().any(|x| x.eq_ignore_ascii_case(&name)) {
            n += 1;
            name = own.rfind('.').filter(|i| *i > 0).map_or_else(|| format!("{own} ({n})"), |i| format!("{} ({n}){}", &own[..i], &own[i..]));
        }
        names.push(name.clone());
        list(p, name, &mut out)?;
    }
    Ok(out)
}
/// How many bytes there are to read.
pub fn size(paths: &[PathBuf]) -> io::Result<u64> {
    Ok(all(paths)?.iter().map(|f| f.2).sum())
}

/// `go` hears after each step how many bytes were read, and ends it by saying no.
pub fn pack(paths: &[PathBuf], out: &mut dyn Write, go: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
    let stop = || io::Error::from(io::ErrorKind::Interrupted);
    let mut w = Writer::new(out);
    for (path, name, size, folder) in all(paths)? {
        let packed = path.extension().is_some_and(|e| PACKED.iter().any(|p| e.eq_ignore_ascii_case(p)));
        if folder {
            w.add_dir(&name, dos_time(&path))?;
        } else if size <= SMALL {
            w.add_prepared(prepare(name, &path)?)?;
            if !go(size) {
                return Err(stop());
            }
        } else if packed {
            // Read twice: how it sums up goes before it.
            let (mut f, mut crc, mut n, mut b) = (fs::File::open(&path)?, 0, 0u64, vec![0; 1 << 20]);
            loop {
                let got = f.read(&mut b)?;
                if got == 0 {
                    break;
                }
                (crc, n) = (crc32(crc, &b[..got]), n + got as u64);
                if !go(0) {
                    return Err(stop());
                }
            }
            w.add_stored(name, &path, crc, n, &mut *go)?;
        } else {
            w.add_stream(name, &path, &mut *go)?;
        }
    }
    w.finish()?.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_folder_travels_whole() {
        let dir = std::env::temp_dir().join(format!("smooth-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Trip").join("Empty")).unwrap();
        std::fs::create_dir_all(dir.join("Other")).unwrap();
        let noise: Vec<u8> = (0..5_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        let files: [(&str, &[u8]); 5] = [("Trip/a.txt", b"hello"), ("Trip/film.mp4", &noise), ("Trip/big.log", &vec![b'x'; 5_000_000]), ("Trip/none", b""), ("Other/a.txt", b"other")];
        for (n, b) in files {
            std::fs::write(dir.join(n), b).unwrap();
        }
        let paths = [dir.join("Trip"), dir.join("Trip").join("a.txt"), dir.join("Other").join("a.txt")];
        let (mut zip, mut seen) = (vec![], 0);
        pack(&paths, &mut zip, &mut |n| {
            seen += n;
            true
        })
        .unwrap();
        assert_eq!((seen, size(&paths).unwrap()), (10_000_015, 10_000_015));
        assert!(zip.len() > 5_000_000 && zip.len() < 5_100_000, "{}", zip.len());
        std::fs::write(dir.join("o.zip"), &zip).unwrap();
        crate::zipx::extract(&dir.join("o.zip"), &dir.join("back"), |_| {}, |_| true).unwrap();
        for (n, b) in files {
            let n = if n == "Other/a.txt" { "a (2).txt" } else { n };
            assert!(std::fs::read(dir.join("back").join(n)).unwrap() == b, "{n}");
        }
        assert!(dir.join("back").join("Trip").join("Empty").is_dir() && dir.join("back").join("a.txt").exists());
        let mut steps = 0;
        let stopped = pack(&paths, &mut io::sink(), &mut |_| {
            steps += 1;
            steps < 3
        });
        assert_eq!((stopped.unwrap_err().kind(), steps), (io::ErrorKind::Interrupted, 3));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
