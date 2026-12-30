//! What the links of the Drop Zone are sealed with, all of it done by Windows.
use windows::core::*;
use windows::Win32::Foundation::STATUS_INVALID_PARAMETER;
use windows::Win32::Security::Cryptography::*;

/// Bytes nobody can guess.
pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    // Without them nothing here would be secret.
    unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().expect("no random numbers");
    b
}
/// So many letters from a list of 32.
pub fn letters(n: usize, from: &[u8; 32]) -> String {
    (0..n).map(|_| from[(random::<1>()[0] & 31) as usize] as char).collect()
}
/// Four digits, each code as likely as any other.
pub fn digits() -> String {
    format!("{:04}", u64::from_le_bytes(random()) % 10_000)
}

fn hmac(key: &[u8], data: &[u8]) -> Result<[u8; 32]> {
    let mut out = [0; 32];
    unsafe { BCryptHash(BCRYPT_HMAC_SHA256_ALG_HANDLE, Some(key), data, &mut out) }.ok()?;
    Ok(out)
}
/// HKDF with SHA-256 (RFC 5869): keys for different purposes out of one secret.
pub fn derive<const N: usize>(secret: &[u8], salt: &[u8], purpose: &[u8]) -> Result<[u8; N]> {
    // No salt means zeros, which is what an empty key is filled up with.
    let root = hmac(if salt.is_empty() { &[0; 32] } else { salt }, secret)?;
    let (mut out, mut block) = ([0; N], vec![]);
    for (n, part) in out.chunks_mut(32).enumerate() {
        block = hmac(&root, &[&block[..], purpose, &[n as u8 + 1]].concat())?.to_vec();
        part.copy_from_slice(&block[..part.len()]);
    }
    Ok(out)
}

/// AES-128-GCM.
pub struct Sealer(BCRYPT_KEY_HANDLE);
// SAFETY: a key may be used from any thread, and this one has a single owner.
unsafe impl Send for Sealer {}
impl Sealer {
    pub fn new(key: &[u8; 16]) -> Result<Sealer> {
        let mut h = BCRYPT_KEY_HANDLE::default();
        unsafe { BCryptGenerateSymmetricKey(BCRYPT_AES_GCM_ALG_HANDLE, &mut h, None, key, 0) }.ok()?;
        Ok(Sealer(h))
    }
    /// Adds the sealed text and its seal to `out`.
    pub fn seal(&self, nonce: &[u8; 12], text: &[u8], out: &mut Vec<u8>) -> Result<()> {
        let (mut nonce, mut tag, mut n) = (*nonce, [0u8; 16], 0);
        let info = info(&mut nonce, &mut tag);
        let at = out.len();
        out.resize(at + text.len(), 0);
        unsafe { BCryptEncrypt(self.0, Some(text), Some(&info as *const _ as _), None, Some(&mut out[at..]), &mut n, BCRYPT_FLAGS(0)) }.ok()?;
        if n as usize != text.len() {
            return Err(STATUS_INVALID_PARAMETER.into());
        }
        out.extend(tag);
        Ok(())
    }
    #[cfg(test)]
    pub fn open(&self, nonce: &[u8; 12], sealed: &[u8]) -> Result<Vec<u8>> {
        let (text, tag) = sealed.split_at(sealed.len() - 16);
        let (mut nonce, mut tag, mut n): (_, [u8; 16], _) = (*nonce, tag.try_into().unwrap(), 0);
        let info = info(&mut nonce, &mut tag);
        let mut out = vec![0; text.len()];
        unsafe { BCryptDecrypt(self.0, Some(text), Some(&info as *const _ as _), None, Some(&mut out), &mut n, BCRYPT_FLAGS(0)) }.ok()?;
        Ok(out)
    }
}
impl Drop for Sealer {
    fn drop(&mut self) {
        unsafe {
            let _ = BCryptDestroyKey(self.0);
        }
    }
}
fn info(nonce: &mut [u8; 12], tag: &mut [u8; 16]) -> BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
    BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        cbSize: size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
        dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
        pbNonce: nonce.as_mut_ptr(),
        cbNonce: 12,
        pbTag: tag.as_mut_ptr(),
        cbTag: 16,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }
    #[test]
    fn keys_are_derived_as_in_the_standard() {
        // RFC 5869, cases 1 and 3.
        let want = "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865";
        assert_eq!(derive::<42>(&[0x0b; 22], &hex("000102030405060708090a0b0c"), &hex("f0f1f2f3f4f5f6f7f8f9")).unwrap()[..], hex(want));
        let want = "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8";
        assert_eq!(derive::<42>(&[0x0b; 22], &[], &[]).unwrap()[..], hex(want));
    }
    #[test]
    fn seals_are_those_of_the_standard() {
        // The first two cases of the paper that describes GCM.
        let mut out = vec![];
        Sealer::new(&[0; 16]).unwrap().seal(&[0; 12], &[], &mut out).unwrap();
        assert_eq!(out, hex("58e2fccefa7e3061367f1d57a4e7455a"));
        out.clear();
        Sealer::new(&[0; 16]).unwrap().seal(&[0; 12], &[0; 16], &mut out).unwrap();
        assert_eq!(out, hex("0388dace60b6a392f328c2b971b2fe78ab6e47d42cec13bdf53a67b21257bddf"));
    }
    #[test]
    fn letters_and_digits_have_their_length() {
        let l = letters(10, smooth_core::share::LETTERS);
        assert!(l.len() == 10 && l != letters(10, smooth_core::share::LETTERS));
        assert!((0..50).all(|_| digits().len() == 4));
    }
}
