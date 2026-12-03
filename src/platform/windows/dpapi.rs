//! Windows DPAPI (`CryptProtectData` / `CryptUnprotectData`) encryption helpers.

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

const DPAPI_ENTROPY: &[u8] = b"CipherClipboard-DPAPI-v1";

/// Encrypts `plaintext` with DPAPI using the application entropy.
///
/// # Errors
/// Returns an [`std::io::Error`] if the input is too large for DPAPI or `CryptProtectData` fails.
pub(crate) fn dpapi_protect(plaintext: &[u8]) -> Result<Vec<u8>, std::io::Error> {
    let in_len = u32::try_from(plaintext.len())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    let entropy_len = u32::try_from(DPAPI_ENTROPY.len())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;

    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: in_len,
        pbData: plaintext.as_ptr().cast_mut(),
    };
    let entropy_blob = CRYPT_INTEGER_BLOB {
        cbData: entropy_len,
        pbData: DPAPI_ENTROPY.as_ptr().cast_mut(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };

    // SAFETY: `pDataIn` and `pEntropy` are input-only per the DPAPI contract; the `.cast_mut()` calls only satisfy `CRYPT_INTEGER_BLOB`'s `*mut u8` field type and are never written through. Both input slices live for the whole call with checked lengths, output is initialized null, and the out-blob buffer is owned by us until `LocalFree`.
    let ok = unsafe {
        CryptProtectData(
            &raw const in_blob,
            std::ptr::null(),
            &raw const entropy_blob,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err(std::io::Error::last_os_error());
    }

    let out_len = usize::try_from(out_blob.cbData).unwrap_or(0);
    // SAFETY: The output pointer was checked non-null and `out_len` comes from `cbData`; the bytes are copied before the owned buffer is freed once.
    let ciphertext = unsafe {
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_len);
        let copied = slice.to_vec();
        let _ = LocalFree(out_blob.pbData.cast::<std::ffi::c_void>());
        copied
    };
    Ok(ciphertext)
}

/// Decrypts DPAPI ciphertext produced by [`dpapi_protect`].
///
/// # Errors
/// Returns an [`std::io::Error`] if the input is too large for DPAPI, `CryptUnprotectData`
/// fails, or the ciphertext was not produced with the application entropy.
pub(crate) fn dpapi_unprotect(
    ciphertext: &[u8],
) -> Result<zeroize::Zeroizing<Vec<u8>>, std::io::Error> {
    use zeroize::Zeroize;

    let in_len = u32::try_from(ciphertext.len())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    let entropy_len = u32::try_from(DPAPI_ENTROPY.len())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;

    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: in_len,
        pbData: ciphertext.as_ptr().cast_mut(),
    };
    let entropy_blob = CRYPT_INTEGER_BLOB {
        cbData: entropy_len,
        pbData: DPAPI_ENTROPY.as_ptr().cast_mut(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };

    // SAFETY: `pDataIn` and `pEntropy` are input-only per the DPAPI contract; the `.cast_mut()` calls only satisfy `CRYPT_INTEGER_BLOB`'s `*mut u8` field type and are never written through. Both input slices live for the whole call with checked lengths, output is initialized null, and the plaintext buffer is owned by us until `LocalFree`.
    let ok = unsafe {
        CryptUnprotectData(
            &raw const in_blob,
            std::ptr::null_mut(),
            &raw const entropy_blob,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err(std::io::Error::last_os_error());
    }

    let out_len = usize::try_from(out_blob.cbData).unwrap_or(0);
    // SAFETY: The output pointer was checked non-null and `out_len` comes from `cbData`; bytes are copied into `Zeroizing`, zeroed, then the owned buffer is freed once.
    let plaintext = unsafe {
        let slice = std::slice::from_raw_parts_mut(out_blob.pbData, out_len);
        let copied = zeroize::Zeroizing::new(slice.to_vec());
        slice.zeroize();
        let _ = LocalFree(out_blob.pbData.cast::<std::ffi::c_void>());
        copied
    };
    Ok(plaintext)
}
