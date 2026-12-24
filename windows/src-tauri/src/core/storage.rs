// The Windows app protects complete settings/token files with user-scoped DPAPI.
// Serialize migrations with writes so an old read can't replace a freshly saved token.
use std::{fs, io, path::Path, sync::Mutex};

static FILE_LOCK: Mutex<()> = Mutex::new(());

#[cfg(windows)]
mod dpapi {
    use std::io;
    use windows::Win32::{
        Foundation::{LocalFree, HLOCAL},
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };

    pub const MARKER: &[u8] = b"Aura-DPAPI-1\n";

    fn input(data: &[u8]) -> io::Result<CRYPT_INTEGER_BLOB> {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: data.len().try_into().map_err(io::Error::other)?,
            pbData: data.as_ptr().cast_mut(),
        })
    }

    // Both DPAPI functions return a LocalAlloc-owned buffer on success.
    fn take(blob: CRYPT_INTEGER_BLOB) -> io::Result<Vec<u8>> {
        if blob.pbData.is_null() {
            return Err(io::Error::other("Empty DPAPI response"));
        }
        unsafe {
            let bytes = std::slice::from_raw_parts(blob.pbData, blob.cbData as usize).to_vec();
            let _ = LocalFree(Some(HLOCAL(blob.pbData.cast())));
            Ok(bytes)
        }
    }

    pub fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
        let mut result = CRYPT_INTEGER_BLOB::default();
        unsafe {
            CryptProtectData(
                &input(data)?,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut result,
            )
            .map_err(io::Error::other)?;
        }
        Ok([MARKER, &take(result)?].concat())
    }

    pub fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
        let mut result = CRYPT_INTEGER_BLOB::default();
        unsafe {
            CryptUnprotectData(
                &input(data)?,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut result,
            )
            .map_err(io::Error::other)?;
        }
        take(result)
    }
}

pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data = fs::read(path)?;
    #[cfg(windows)]
    {
        if let Some(encrypted) = data.strip_prefix(dpapi::MARKER) {
            return dpapi::unprotect(encrypted);
        }
        if serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(&data).is_ok() {
            replace(path, &dpapi::protect(&data)?)?;
        }
    }
    Ok(data)
}

pub fn write(path: &Path, data: &[u8]) -> io::Result<()> {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(windows)]
    {
        // Never overwrite an encrypted file from another account or a damaged profile.
        if let Ok(previous) = fs::read(path) {
            if let Some(encrypted) = previous.strip_prefix(dpapi::MARKER) {
                dpapi::unprotect(encrypted)?;
            }
        }
        replace(path, &dpapi::protect(data)?)
    }
    #[cfg(not(windows))]
    replace(path, data)
}

fn replace(path: &Path, data: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let temp = path.with_extension(super::crypto::random_hex(12));
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp)?;
    let result = file.write_all(data).and_then(|_| file.sync_all());
    drop(file);
    result
        .and_then(|_| fs::rename(&temp, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&temp);
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_and_replace_legacy_settings() {
        let path = std::env::temp_dir().join(crate::core::crypto::random_hex(16));
        let original = br#"{"apiKey":"synthetic"}"#;
        fs::write(&path, original).unwrap();
        assert_eq!(read(&path).unwrap(), original);
        #[cfg(windows)]
        assert!(fs::read(&path).unwrap().starts_with(dpapi::MARKER));
        write(&path, b"{}").unwrap();
        assert_eq!(read(&path).unwrap(), b"{}");
        fs::remove_file(path).unwrap();
    }
}
