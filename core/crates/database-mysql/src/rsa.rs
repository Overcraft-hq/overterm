//! caching_sha2_password's full sign-in on a plain socket: the password,
//! XORed with the handshake's seed, encrypted to the server's RSA public key
//! with OAEP (SHA-1, MGF1-SHA-1, no label) — what libmysqlclient does with
//! OpenSSL's `RSA_PKCS1_OAEP_PADDING`. Only public-key encryption: no private
//! key is read, nothing is signed or decrypted.

use base64::Engine;
use num_bigint::BigUint;
use sha1::{Digest, Sha1};
use zeroize::Zeroizing;

const HASH: usize = 20;

/// The modulus and exponent of a PEM public key: SubjectPublicKeyInfo
/// (`BEGIN PUBLIC KEY`, what MySQL sends) or PKCS#1 (`BEGIN RSA PUBLIC KEY`).
pub fn public_key(pem: &[u8]) -> Result<(BigUint, BigUint), String> {
    let text = String::from_utf8_lossy(pem);
    let body: String = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("-----"))
        .collect();
    let der = base64::engine::general_purpose::STANDARD
        .decode(body.trim_end_matches('\0'))
        .map_err(|_| "The server's RSA key isn't PEM.".to_string())?;
    let refused = || "The server's RSA key couldn't be read.".to_string();
    let (outer, _) = element(&der, 0x30).ok_or_else(refused)?;
    // SubjectPublicKeyInfo: an algorithm, then the key in a bit string.
    let pkcs1 = match element(outer, 0x30) {
        Some((algorithm, rest)) if element(algorithm, 0x06).is_some() => {
            let (bits, _) = element(rest, 0x03).ok_or_else(refused)?;
            let (unused, key) = bits.split_first().ok_or_else(refused)?;
            if *unused != 0 {
                return Err(refused());
            }
            element(key, 0x30).ok_or_else(refused)?.0
        }
        _ => outer,
    };
    let (modulus, rest) = element(pkcs1, 0x02).ok_or_else(refused)?;
    let (exponent, _) = element(rest, 0x02).ok_or_else(refused)?;
    Ok((BigUint::from_bytes_be(modulus), BigUint::from_bytes_be(exponent)))
}

/// One DER element of `tag` at the start of `bytes`: its contents and what follows.
fn element(bytes: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
    let (&first, rest) = bytes.split_first()?;
    if first != tag {
        return None;
    }
    let (&length, mut rest) = rest.split_first()?;
    let length = if length < 0x80 {
        usize::from(length)
    } else {
        let count = usize::from(length & 0x7f);
        if count == 0 || count > 4 || rest.len() < count {
            return None;
        }
        let (digits, after) = rest.split_at(count);
        rest = after;
        digits.iter().fold(0usize, |sum, digit| (sum << 8) | usize::from(*digit))
    };
    (rest.len() >= length).then(|| rest.split_at(length))
}

fn mgf1(seed: &[u8], length: usize) -> Vec<u8> {
    let mut mask = Vec::with_capacity(length + HASH);
    let mut counter: u32 = 0;
    while mask.len() < length {
        let mut hasher = Sha1::new();
        hasher.update(seed);
        hasher.update(counter.to_be_bytes());
        mask.extend_from_slice(&hasher.finalize());
        counter += 1;
    }
    mask.truncate(length);
    mask
}

/// `message` encrypted to `pem`'s key with OAEP; `seed` is OAEP's random
/// seed (20 bytes).
pub fn encrypt_with(pem: &[u8], message: &[u8], seed: &[u8; HASH]) -> Result<Vec<u8>, String> {
    let (modulus, exponent) = public_key(pem)?;
    let size = modulus.bits().div_ceil(8) as usize;
    if size < 2 * HASH + 2 || message.len() > size - 2 * HASH - 2 {
        return Err("The password is too long for the server's RSA key.".into());
    }
    let mut block = Zeroizing::new(Vec::with_capacity(size - HASH - 1));
    block.extend_from_slice(&Sha1::digest(b""));
    block.resize(size - message.len() - HASH - 2, 0);
    block.push(1);
    block.extend_from_slice(message);
    for (byte, mask) in block.iter_mut().zip(mgf1(seed, size - HASH - 1)) {
        *byte ^= mask;
    }
    let mut masked_seed = *seed;
    for (byte, mask) in masked_seed.iter_mut().zip(mgf1(&block, HASH)) {
        *byte ^= mask;
    }
    let mut encoded = Zeroizing::new(Vec::with_capacity(size));
    encoded.push(0);
    encoded.extend_from_slice(&masked_seed);
    encoded.extend_from_slice(&block);
    let number = BigUint::from_bytes_be(&encoded);
    if number >= modulus {
        return Err("The server's RSA key couldn't be used.".into());
    }
    let encrypted = number.modpow(&exponent, &modulus).to_bytes_be();
    let mut out = vec![0; size - encrypted.len()];
    out.extend_from_slice(&encrypted);
    Ok(out)
}

/// The password for caching_sha2_password's full sign-in: NUL-terminated,
/// XORed with the seed, encrypted to the server's key.
pub fn scrambled_password(pem: &[u8], password: &[u8], seed: &[u8]) -> Result<Vec<u8>, String> {
    if seed.is_empty() {
        return Err("The server sent no seed to sign in with.".into());
    }
    let mut message = Zeroizing::new(password.to_vec());
    message.push(0);
    for (at, byte) in message.iter_mut().enumerate() {
        *byte ^= seed[at % seed.len()];
    }
    let mut random = [0u8; HASH];
    getrandom::fill(&mut random).map_err(|_| "No random bytes for the sign-in.".to_string())?;
    encrypt_with(pem, &message, &random)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mgf1_is_the_rfc_s() {
        // MGF1-SHA-1 of "foo", 3 bytes: 0x1ac907 (a common test vector).
        assert_eq!(mgf1(b"foo", 3), [0x1a, 0xc9, 0x07]);
        assert_eq!(mgf1(b"bar", 5), [0xbc, 0x0c, 0x65, 0x5e, 0x01]);
    }

    #[test]
    fn a_key_that_isnt_one_is_said() {
        assert!(
            public_key(b"-----BEGIN PUBLIC KEY-----\nnot base64!\n-----END PUBLIC KEY-----")
                .is_err()
        );
        assert!(public_key(b"-----BEGIN PUBLIC KEY-----\nAAAA\n-----END PUBLIC KEY-----").is_err());
    }
}
