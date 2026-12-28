//! O5LOGON, the password sign-in: the server sends its half of a session key
//! encrypted with a key only the password makes; the client sends its half
//! and the password, both encrypted, and checks the server's answer — proof
//! the server knew the password too. 12c verifiers derive the password's key
//! through PBKDF2-SHA512, 11g ones through SHA-1 (python-oracledb's and
//! OracleNIO's `generateVerifier`, Apache-2.0).
//!
//! Nothing here keeps the password: what it makes is zeroed when dropped.

use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use md5::Md5;
use sha1::{Digest, Sha1};
use sha2::Sha512;
use std::num::NonZeroU32;
use zeroize::Zeroizing;

use crate::buf::{from_hex, hex_upper};

pub const VERIFIER_11G_1: u32 = 0xb152;
pub const VERIFIER_11G_2: u32 = 0x1b25;
pub const VERIFIER_12C: u32 = 0x4815;

/// A key, zeroed when dropped.
pub type Key = Zeroizing<Vec<u8>>;

/// What the server's first answer gave for the sign-in.
#[derive(Debug, Clone, Default)]
pub struct Challenge {
    /// AUTH_VFR_DATA's flags: which verifier the password has.
    pub verifier_type: u32,
    pub verifier_data: String,
    pub session_key: String,
    pub csk_salt: Option<String>,
    pub vgen_count: Option<u32>,
    pub sder_count: Option<u32>,
}

/// What the client sends back, and the key that checks the server's reply.
pub struct Answer {
    pub session_key: String,
    pub password: String,
    pub speedy_key: Option<String>,
    pub combo_key: Zeroizing<Vec<u8>>,
}

impl std::fmt::Debug for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Answer").finish_non_exhaustive()
    }
}

/// What can go wrong making the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// A verifier older than 11g (or none): the password can't be sent.
    Verifier(u32),
    Missing(&'static str),
}

/// The bytes O5LOGON's fixed IV-zero CBC makes.
pub fn encrypt_cbc(key: &[u8], plain: &[u8], pad: bool) -> Vec<u8> {
    let mut data = plain.to_vec();
    if pad {
        let n = 16 - data.len() % 16;
        data.extend(std::iter::repeat_n(n as u8, n));
    } else if !data.len().is_multiple_of(16) {
        data.resize(data.len().div_ceil(16) * 16, 0);
    }
    let mut previous = [0u8; 16];
    for block in data.chunks_mut(16) {
        for (b, p) in block.iter_mut().zip(previous) {
            *b ^= p;
        }
        encrypt_block(key, block);
        previous.copy_from_slice(block);
    }
    data
}

/// Its inverse, without removing any padding.
pub fn decrypt_cbc(key: &[u8], encrypted: &[u8]) -> Vec<u8> {
    let mut data = encrypted[..encrypted.len() / 16 * 16].to_vec();
    let mut previous = [0u8; 16];
    for block in data.chunks_mut(16) {
        let mut this = [0u8; 16];
        this.copy_from_slice(block);
        decrypt_block(key, block);
        for (b, p) in block.iter_mut().zip(previous) {
            *b ^= p;
        }
        previous = this;
    }
    data
}

fn encrypt_block(key: &[u8], block: &mut [u8]) {
    let mut array = aes::Block::try_from(&block[..]).expect("a 16-byte block");
    match key.len() {
        16 => aes::Aes128::new_from_slice(key).expect("a key").encrypt_block(&mut array),
        24 => aes::Aes192::new_from_slice(key).expect("a key").encrypt_block(&mut array),
        _ => aes::Aes256::new_from_slice(&key[..32]).expect("a key").encrypt_block(&mut array),
    }
    block.copy_from_slice(&array);
}

fn decrypt_block(key: &[u8], block: &mut [u8]) {
    let mut array = aes::Block::try_from(&block[..]).expect("a 16-byte block");
    match key.len() {
        16 => aes::Aes128::new_from_slice(key).expect("a key").decrypt_block(&mut array),
        24 => aes::Aes192::new_from_slice(key).expect("a key").decrypt_block(&mut array),
        _ => aes::Aes256::new_from_slice(&key[..32]).expect("a key").decrypt_block(&mut array),
    }
    block.copy_from_slice(&array);
}

/// PBKDF2-HMAC-SHA512.
pub fn derive(secret: &[u8], salt: &[u8], length: usize, iterations: u32) -> Zeroizing<Vec<u8>> {
    let mut out = Zeroizing::new(vec![0u8; length]);
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA512,
        NonZeroU32::new(iterations.max(1)).expect("at least one"),
        salt,
        secret,
        &mut out,
    );
    out
}

/// The key the password makes for this verifier (AES-192 for 11g, AES-256
/// for 12c), and for 12c the PBKDF2 key the speedy key carries.
pub fn password_hash(
    password: &[u8],
    challenge: &Challenge,
) -> Result<(Key, Option<Key>), Refused> {
    let data = from_hex(&challenge.verifier_data).ok_or(Refused::Missing("AUTH_VFR_DATA"))?;
    match challenge.verifier_type {
        VERIFIER_11G_1 | VERIFIER_11G_2 => {
            let mut sha = Sha1::new();
            sha.update(password);
            sha.update(&data);
            let mut hash = Zeroizing::new(sha.finalize().to_vec());
            hash.extend_from_slice(&[0; 4]);
            Ok((hash, None))
        }
        VERIFIER_12C => {
            let iterations =
                challenge.vgen_count.ok_or(Refused::Missing("AUTH_PBKDF2_VGEN_COUNT"))?;
            let mut salt = data.clone();
            salt.extend_from_slice(b"AUTH_PBKDF2_SPEEDY_KEY");
            let key = derive(password, &salt, 64, iterations);
            let mut sha = Sha512::new();
            sha.update(&key[..]);
            sha.update(&data);
            let hash = Zeroizing::new(sha.finalize()[..32].to_vec());
            Ok((hash, Some(key)))
        }
        other => Err(Refused::Verifier(other)),
    }
}

/// The combo key both sides make from the two halves of the session key.
pub fn combo_key(
    challenge: &Challenge,
    part_a: &[u8],
    part_b: &[u8],
    key_length: usize,
) -> Result<Zeroizing<Vec<u8>>, Refused> {
    if part_a.len() == 48 {
        // An 11g server's longer key: its middle halves XORed, then MD5.
        let mixed: Zeroizing<Vec<u8>> = Zeroizing::new(
            part_a[16..40].iter().zip(&part_b[16..40]).map(|(a, b)| a ^ b).collect(),
        );
        let mut out = Zeroizing::new(Md5::digest(&mixed[..16]).to_vec());
        out.extend_from_slice(&Md5::digest(&mixed[16..]));
        out.truncate(key_length);
        return Ok(out);
    }
    let salt = challenge
        .csk_salt
        .as_deref()
        .and_then(from_hex)
        .ok_or(Refused::Missing("AUTH_PBKDF2_CSK_SALT"))?;
    let iterations = challenge.sder_count.ok_or(Refused::Missing("AUTH_PBKDF2_SDER_COUNT"))?;
    let mut temp = Zeroizing::new(part_b[..key_length.min(part_b.len())].to_vec());
    temp.extend_from_slice(&part_a[..key_length.min(part_a.len())]);
    let text = Zeroizing::new(hex_upper(&temp));
    Ok(derive(text.as_bytes(), &salt, key_length, iterations))
}

/// The client's answer, with the randomness given: its half of the session
/// key (48 bytes) and the password's and the speedy key's salts (16 each);
/// tests give their own, the driver fresh bytes.
pub fn answer_with(
    password: &[u8],
    challenge: &Challenge,
    random: &[u8; 80],
) -> Result<Answer, Refused> {
    let (hash, password_key) = password_hash(password, challenge)?;
    let key_length = if password_key.is_some() { 32 } else { 24 };
    let server_key = from_hex(&challenge.session_key).ok_or(Refused::Missing("AUTH_SESSKEY"))?;
    let part_a = Zeroizing::new(decrypt_cbc(&hash, &server_key));
    let part_b = Zeroizing::new(random[..part_a.len().min(48)].to_vec());
    let encrypted = encrypt_cbc(&hash, &part_b, true);
    let session_key = hex_upper(&encrypted[..part_a.len().min(48)]);
    let combo = combo_key(challenge, &part_a, &part_b, key_length)?;
    let speedy_key = password_key.map(|key| {
        let mut plain = Zeroizing::new(random[64..80].to_vec());
        plain.extend_from_slice(&key);
        hex_upper(&encrypt_cbc(&combo, &plain, true)[..80])
    });
    let mut salted = Zeroizing::new(random[48..64].to_vec());
    salted.extend_from_slice(password);
    let encrypted_password = hex_upper(&encrypt_cbc(&combo, &salted, true));
    Ok(Answer { session_key, password: encrypted_password, speedy_key, combo_key: combo })
}

/// [`answer_with`] with fresh random bytes.
pub fn answer(password: &[u8], challenge: &Challenge) -> Result<Answer, Refused> {
    let mut random = Zeroizing::new([0u8; 80]);
    getrandom::fill(&mut random[..]).map_err(|_| Refused::Missing("randomness"))?;
    answer_with(password, challenge, &random)
}

/// Whether AUTH_SVR_RESPONSE proves the server knew the password.
pub fn server_proved(combo_key: &[u8], response: &str) -> bool {
    let Some(encrypted) = from_hex(response) else {
        return false;
    };
    let plain = decrypt_cbc(combo_key, &encrypted);
    plain.get(16..32) == Some(b"SERVER_TO_CLIENT".as_slice())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FIPS-197's AES-256 example, through one CBC block with a zero IV.
    #[test]
    fn aes_is_aes() {
        let key: Vec<u8> = (0u8..32).collect();
        let plain = from_hex("00112233445566778899aabbccddeeff").unwrap();
        let encrypted = encrypt_cbc(&key, &plain, false);
        assert_eq!(hex_upper(&encrypted), "8EA2B7CA516745BFEAFC49904B496089");
        assert_eq!(decrypt_cbc(&key, &encrypted), plain);
        let key192: Vec<u8> = (0u8..24).collect();
        assert_eq!(
            hex_upper(&encrypt_cbc(&key192, &plain, false)),
            "DDA97CA4864CDFE06EAF70A0EC0D7191"
        );
        // Padding always adds: a whole block when the text fills its last.
        assert_eq!(encrypt_cbc(&key, &[1; 16], true).len(), 32);
        assert_eq!(encrypt_cbc(&key, &[1; 15], true).len(), 16);
    }

    /// `password`/`salt`, one iteration, 64 bytes: what Python's hashlib says.
    #[test]
    fn pbkdf2_sha512_is_pbkdf2() {
        let key = derive(b"password", b"salt", 64, 1);
        assert_eq!(
            hex_upper(&key),
            "867F70CF1ADE02CFF3752599A3A53DC4AF34C7A669815AE5D513554E1C8CF252C02D470A285A0501BAD999BFE943C08F050235D7D68B1DA55E63F73B60A57FCE"
        );
    }

    /// The server's side, as a stand-in does it: its half encrypted with
    /// the password's key, then the client's password read back and the
    /// server's proof checked by the client.
    #[test]
    fn both_sides_agree_for_12c_and_11g() {
        for verifier_type in [VERIFIER_12C, VERIFIER_11G_1] {
            let mut challenge = Challenge {
                verifier_type,
                verifier_data: "A1B2C3D4E5F60718293A4B5C6D7E8F90".into(),
                csk_salt: Some(
                    "00112233445566778899AABBCCDDEEFF00112233445566778899AABBCCDDEEFF".into(),
                ),
                vgen_count: Some(4096),
                sder_count: Some(3),
                ..Challenge::default()
            };
            let password = b"s3cret pass";
            let (hash, _) = password_hash(password, &challenge).unwrap();
            let part_a = [0x5au8; 32];
            challenge.session_key = hex_upper(&encrypt_cbc(&hash, &part_a, false));
            let random: [u8; 80] = std::array::from_fn(|it| it as u8 * 3);
            let answer = answer_with(password, &challenge, &random).unwrap();
            // The server reads the client's half and makes the same combo key.
            let part_b = decrypt_cbc(&hash, &from_hex(&answer.session_key).unwrap());
            assert_eq!(part_b, random[..32]);
            let key_length = if verifier_type == VERIFIER_12C { 32 } else { 24 };
            let combo = combo_key(&challenge, &part_a, &part_b, key_length).unwrap();
            assert_eq!(&combo[..], &answer.combo_key[..]);
            let plain = decrypt_cbc(&combo, &from_hex(&answer.password).unwrap());
            let pad = *plain.last().unwrap() as usize;
            assert_eq!(&plain[16..plain.len() - pad], password);
            assert_eq!(answer.speedy_key.is_some(), verifier_type == VERIFIER_12C);
            let mut proof = vec![9u8; 16];
            proof.extend_from_slice(b"SERVER_TO_CLIENT");
            assert!(server_proved(&combo, &hex_upper(&encrypt_cbc(&combo, &proof, true))));
            assert!(!server_proved(&combo, &hex_upper(&encrypt_cbc(&[1; 32], &proof, true))));
        }
        let old = Challenge { verifier_type: 0x939, ..Challenge::default() };
        assert_eq!(answer(b"x", &old).err(), Some(Refused::Verifier(0x939)));
    }

    /// An 11g server's 48-byte half: the MD5 mix.
    #[test]
    fn an_11g_key_of_48_bytes_mixes_through_md5() {
        let challenge = Challenge::default();
        let combo = combo_key(&challenge, &[1; 48], &[3; 48], 24).unwrap();
        let mut expected = Md5::digest([2u8; 16]).to_vec();
        expected.extend_from_slice(&Md5::digest([2u8; 8]));
        expected.truncate(24);
        assert_eq!(&combo[..], &expected[..]);
    }
}
