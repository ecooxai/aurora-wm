use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// One text/uri-list entry. Preserve Unix pathname bytes, including symlink names.
pub(crate) fn list_entry(path: &Path) -> Option<String> {
    let absolute = std::path::absolute(path).ok()?;
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut uri = String::from("file://");
    for &byte in absolute.as_os_str().as_bytes() {
        if byte == 0 {
            return None;
        }
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push('%');
            uri.push(char::from(HEX[usize::from(byte >> 4)]));
            uri.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    uri.push_str("\r\n");
    Some(uri)
}

pub(crate) fn local_paths(data: &[u8]) -> impl Iterator<Item = PathBuf> + '_ {
    data.split(|&byte| byte == b'\n').filter_map(|line| {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        local_path(std::str::from_utf8(line).ok()?)
    })
}

fn local_path(uri: &str) -> Option<PathBuf> {
    let (scheme, resource) = uri.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    let path = if let Some(rest) = resource.strip_prefix("//") {
        let (authority, path) = rest.split_at(rest.find('/')?);
        if !authority.is_empty() && !authority.eq_ignore_ascii_case("localhost") {
            return None;
        }
        path
    } else {
        resource
    };
    if !path.starts_with('/') {
        return None;
    }

    let mut decoded = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(byte) = bytes.next() {
        match byte {
            b'%' => {
                let high = char::from(bytes.next()?).to_digit(16)?;
                let low = char::from(bytes.next()?).to_digit(16)?;
                let value = (high * 16 + low) as u8;
                // An escaped component cannot contain a Unix path separator or NUL.
                if matches!(value, 0 | b'/') {
                    return None;
                }
                decoded.push(value);
            }
            b'#' | b'?' | 0..=31 | 127 => return None,
            // Accept legacy senders' raw UTF-8 and spaces; our producer escapes them.
            _ => decoded.push(byte),
        }
    }
    Some(PathBuf::from(OsString::from_vec(decoded)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn reserved_and_unix_filename_bytes_round_trip_exactly_once() {
        let path = Path::new(OsStr::from_bytes(b"/tmp/a #literal%20?\xc3\xa9\xff\r\n"));
        let encoded = list_entry(path).unwrap();
        assert_eq!(encoded, "file:///tmp/a%20%23literal%2520%3F%C3%A9%FF%0D%0A\r\n");
        assert_eq!(local_paths(encoded.as_bytes()).collect::<Vec<_>>(), [path]);
        assert_eq!(list_entry(Path::new(OsStr::from_bytes(b"/bad\0path"))), None);

        let unresolved = Path::new("/tmp/symlink/../file");
        assert_eq!(local_paths(list_entry(unresolved).unwrap().as_bytes()).next().as_deref(), Some(unresolved));
        let relative = Path::new("some folder/name");
        assert_eq!(local_paths(list_entry(relative).unwrap().as_bytes()).next(),
                   Some(std::env::current_dir().unwrap().join(relative)));
    }

    #[test]
    fn uri_list_accepts_only_local_absolute_paths_and_skips_bad_records() {
        let list = b"# comment\r\nFILE://LOCALHOST/tmp/a%23b\r\nfile:/tmp/legacy name\nfile:///tmp/%ff\r\n";
        let paths: Vec<_> = local_paths(list).collect();
        assert_eq!(paths, [PathBuf::from("/tmp/a#b"), PathBuf::from("/tmp/legacy name"),
                           PathBuf::from(OsStr::from_bytes(b"/tmp/\xff"))]);
        for invalid in ["file://other/tmp/a", "file://user@localhost/tmp/a", "file:relative",
                        "file:///tmp/%", "file:///tmp/%0", "file:///tmp/%GG", "file:///tmp/%00",
                        "file:///tmp/%2F", "file:///tmp/part#fragment", "file:///tmp/q?query",
                        "https://localhost/tmp/a", "file:///tmp/\0"] {
            assert!(local_path(invalid).is_none(), "{invalid:?}");
        }
        assert_eq!(local_paths(b"file:///tmp/\xff\nfile:///ok\n").collect::<Vec<_>>(), [Path::new("/ok")]);
    }
}
