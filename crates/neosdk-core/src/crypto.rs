//! Small cryptographic helpers built on maintained crates.

use aes_gcm::aead::{Aead as _, Payload};
use aes_gcm::{Aes256Gcm, KeyInit as _, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hkdf::Hkdf;
use rand::RngCore as _;
use rand::rngs::OsRng;
use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;
use thiserror::Error;
use zeroize::Zeroize as _;

use crate::secret::SecretString;

const VERSION: u8 = 1;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const MIN_KEY_BYTES: usize = 32;

/// Cryptographic operation failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum CryptoError {
    /// Master key is shorter than 32 bytes.
    #[error("master key must be at least 32 bytes")]
    KeyTooShort,
    /// Key derivation or cipher initialization failed.
    #[error("cryptographic key setup failed")]
    KeySetup,
    /// Encryption failed.
    #[error("encryption failed")]
    Encrypt,
    /// Decryption failed or authentication did not match.
    #[error("decryption failed")]
    Decrypt,
    /// Ciphertext format is invalid or unsupported.
    #[error("invalid ciphertext format")]
    InvalidFormat,
}

/// Generates a 256-bit random token encoded as unpadded base64url.
#[must_use]
pub fn random_token() -> SecretString {
    let mut bytes = [0_u8; 32];
    OsRng.fill_bytes(&mut bytes);
    SecretString::new(URL_SAFE_NO_PAD.encode(bytes))
}

/// Computes SHA-256.
#[must_use]
pub fn sha256(value: &[u8]) -> [u8; 32] {
    let digest = Sha256::digest(value);
    let mut output = [0_u8; 32];
    output.copy_from_slice(&digest);
    output
}

/// Compares two byte slices in constant time.
///
/// Both inputs are digested with SHA-256 and the fixed-size digests are
/// compared with `subtle`, avoiding early returns on differing lengths.
#[must_use]
pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    let left_digest = sha256(left);
    let right_digest = sha256(right);
    left_digest.ct_eq(&right_digest).into()
}

/// Computes the PKCE S256 challenge for a verifier.
#[must_use]
pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(sha256(verifier.as_bytes()))
}

/// Authenticated encryption for application secrets with row-bound AAD.
#[derive(Clone)]
pub struct TokenCipher {
    cipher: Aes256Gcm,
}

impl std::fmt::Debug for TokenCipher {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("TokenCipher(***)")
    }
}

impl TokenCipher {
    /// Derives an AES-256-GCM key from a master key with HKDF-SHA-256.
    ///
    /// # Errors
    ///
    /// Returns [`CryptoError::KeyTooShort`] when the master key is shorter than
    /// 32 bytes, or [`CryptoError::KeySetup`] if the cipher cannot be built.
    pub fn new(master_key: &SecretString) -> Result<Self, CryptoError> {
        let bytes = master_key.expose_secret().as_bytes();
        if bytes.len() < MIN_KEY_BYTES {
            return Err(CryptoError::KeyTooShort);
        }
        let hkdf = Hkdf::<Sha256>::new(Some(b"neosdk.session.v1"), bytes);
        let mut key = [0_u8; 32];
        let result = hkdf
            .expand(b"aes-256-gcm", &mut key)
            .map_err(|_| CryptoError::KeySetup)
            .and_then(|()| Aes256Gcm::new_from_slice(&key).map_err(|_| CryptoError::KeySetup));
        key.zeroize();
        Ok(Self { cipher: result? })
    }

    /// Encrypts a secret bound to the given additional authenticated data.
    ///
    /// # Errors
    ///
    /// Returns [`CryptoError::Encrypt`] when encryption fails.
    pub fn seal(&self, aad: &[u8], plaintext: &SecretString) -> Result<Vec<u8>, CryptoError> {
        let mut nonce = [0_u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce);
        let ciphertext = self
            .cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: plaintext.expose_secret().as_bytes(),
                    aad,
                },
            )
            .map_err(|_| CryptoError::Encrypt)?;
        let mut output = Vec::with_capacity(1 + NONCE_LEN + ciphertext.len());
        output.push(VERSION);
        output.extend_from_slice(&nonce);
        output.extend_from_slice(&ciphertext);
        Ok(output)
    }

    /// Decrypts a value produced by [`TokenCipher::seal`].
    ///
    /// # Errors
    ///
    /// Returns [`CryptoError::InvalidFormat`] for malformed input and
    /// [`CryptoError::Decrypt`] when authentication fails.
    pub fn open(&self, aad: &[u8], ciphertext: &[u8]) -> Result<SecretString, CryptoError> {
        if ciphertext.len() < 1 + NONCE_LEN + TAG_LEN {
            return Err(CryptoError::InvalidFormat);
        }
        if ciphertext[0] != VERSION {
            return Err(CryptoError::InvalidFormat);
        }
        let nonce = &ciphertext[1..1 + NONCE_LEN];
        let body = &ciphertext[1 + NONCE_LEN..];
        let mut plaintext = self
            .cipher
            .decrypt(Nonce::from_slice(nonce), Payload { msg: body, aad })
            .map_err(|_| CryptoError::Decrypt)?;
        let result = std::str::from_utf8(&plaintext)
            .map(str::to_owned)
            .map_err(|_| CryptoError::Decrypt);
        plaintext.zeroize();
        Ok(SecretString::new(result?))
    }
}

#[cfg(test)]
mod tests {
    use super::{CryptoError, TokenCipher, constant_time_eq, pkce_challenge, random_token, sha256};
    use crate::SecretString;

    fn key() -> SecretString {
        SecretString::new("0123456789abcdef0123456789abcdef")
    }

    #[test]
    fn pkce_matches_rfc7636_example() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn random_tokens_are_unique_and_hashes_stable() {
        assert_ne!(
            random_token().expose_secret(),
            random_token().expose_secret()
        );
        assert_eq!(random_token().expose_secret().len(), 43);
        assert_eq!(sha256(b"abc"), sha256(b"abc"));
        assert_ne!(sha256(b"abc"), sha256(b"abd"));
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
    }

    #[test]
    fn token_cipher_binds_aad_and_rejects_tampering() {
        let cipher = TokenCipher::new(&key()).expect("cipher");
        let plaintext = SecretString::new("refresh-secret");
        let sealed = cipher.seal(b"session-1", &plaintext).expect("seal");
        assert_eq!(
            cipher
                .open(b"session-1", &sealed)
                .expect("open")
                .expose_secret(),
            "refresh-secret"
        );
        assert_eq!(
            cipher.open(b"session-2", &sealed).expect_err("wrong aad"),
            CryptoError::Decrypt
        );
        let mut tampered = sealed;
        tampered[5] ^= 1;
        assert_eq!(
            cipher.open(b"session-1", &tampered).expect_err("tampered"),
            CryptoError::Decrypt
        );
        assert_eq!(
            TokenCipher::new(&SecretString::new("short")).expect_err("short key"),
            CryptoError::KeyTooShort
        );
        assert_eq!(format!("{cipher:?}"), "TokenCipher(***)");
    }

    #[test]
    fn ciphertext_format_is_versioned() {
        let cipher = TokenCipher::new(&key()).expect("cipher");
        let sealed = cipher
            .seal(b"aad", &SecretString::new("value"))
            .expect("seal");
        assert_eq!(sealed[0], 1);
        assert!(sealed.len() >= 1 + 12 + 16);
        assert_eq!(
            cipher
                .open(
                    b"aad",
                    &[
                        2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                        0, 0, 0, 0
                    ]
                )
                .expect_err("unknown version"),
            CryptoError::InvalidFormat
        );
    }
}
