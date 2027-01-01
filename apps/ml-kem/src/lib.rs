//! ML-KEM key encapsulation (FIPS 203) for all three parameter sets.
//!
//! The algorithm comes from RustCrypto's `ml-kem` crate; this crate gives it a byte-oriented API
//! that the browser demo can call, and keeps key handling in one place. It does not implement any
//! primitive itself.

use ml_kem::array::sizes::{U32, U64};
use ml_kem::{Decapsulate, Encapsulate, FromSeed, Kem, Key, KeyExport, TryKeyInit};
use zeroize::Zeroizing;

#[cfg(test)]
mod known_answers;

/// A decapsulation key is stored as its 64-byte seed `d || z` (FIPS 203 section 7.1), the same
/// size for every parameter set. The expanded form is derived from it when needed.
pub const SEED_LEN: usize = 64;
/// Every parameter set produces a 32-byte shared key.
pub const SHARED_KEY_LEN: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParameterSet {
    /// NIST security category 1.
    MlKem512,
    /// NIST security category 3. The default choice in most protocols.
    MlKem768,
    /// NIST security category 5.
    MlKem1024,
}

impl ParameterSet {
    pub const ALL: [Self; 3] = [Self::MlKem512, Self::MlKem768, Self::MlKem1024];

    /// Encapsulation key size in bytes (FIPS 203, table 3).
    pub fn encapsulation_key_len(self) -> usize {
        match self {
            Self::MlKem512 => 800,
            Self::MlKem768 => 1184,
            Self::MlKem1024 => 1568,
        }
    }

    /// Ciphertext size in bytes (FIPS 203, table 3).
    pub fn ciphertext_len(self) -> usize {
        match self {
            Self::MlKem512 => 768,
            Self::MlKem768 => 1088,
            Self::MlKem1024 => 1568,
        }
    }
}

/// Deliberately not `Debug`, so the decapsulation key can't end up in a log.
pub struct KeyPair {
    /// The private seed `d || z`. Zeroized when dropped.
    pub decapsulation_key: Zeroizing<[u8; SEED_LEN]>,
    pub encapsulation_key: Vec<u8>,
}

/// Deliberately not `Debug`, so the shared key can't end up in a log.
pub struct Encapsulated {
    /// Sent to the holder of the decapsulation key.
    pub ciphertext: Vec<u8>,
    /// Kept by the sender. Zeroized when dropped.
    pub shared_key: Zeroizing<[u8; SHARED_KEY_LEN]>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The OS random number generator failed.
    Random,
    /// Wrong length for this parameter set, or a coefficient is not reduced modulo q (the
    /// encapsulation key check in FIPS 203 section 7.2).
    EncapsulationKey,
    /// Wrong ciphertext length for this parameter set.
    CiphertextLength,
}

/// A fresh key pair. The seed comes from the OS CSPRNG.
pub fn generate(params: ParameterSet) -> Result<KeyPair, Error> {
    let mut seed = Zeroizing::new([0u8; SEED_LEN]);
    getrandom::fill(&mut *seed).map_err(|_| Error::Random)?;
    let encapsulation_key = match params {
        ParameterSet::MlKem512 => encapsulation_key::<ml_kem::MlKem512>(&seed),
        ParameterSet::MlKem768 => encapsulation_key::<ml_kem::MlKem768>(&seed),
        ParameterSet::MlKem1024 => encapsulation_key::<ml_kem::MlKem1024>(&seed),
    };
    Ok(KeyPair {
        decapsulation_key: seed,
        encapsulation_key,
    })
}

/// Makes a fresh shared key and encrypts it to `encapsulation_key`.
///
/// `ml-kem` draws the 32-byte message `m` from the OS CSPRNG through `getrandom`, and panics if
/// the OS generator fails. A repeated `m` would repeat the shared key, so it is never reused or
/// supplied by the caller.
pub fn encapsulate(params: ParameterSet, encapsulation_key: &[u8]) -> Result<Encapsulated, Error> {
    match params {
        ParameterSet::MlKem512 => encapsulate_with::<ml_kem::MlKem512>(encapsulation_key),
        ParameterSet::MlKem768 => encapsulate_with::<ml_kem::MlKem768>(encapsulation_key),
        ParameterSet::MlKem1024 => encapsulate_with::<ml_kem::MlKem1024>(encapsulation_key),
    }
}

/// Recovers the shared key from `ciphertext`.
///
/// A ciphertext of the right length never fails. If it was modified, or made for another key,
/// ML-KEM's implicit rejection (FIPS 203 algorithm 18) returns an unrelated pseudorandom key
/// instead of an error, so an attacker learns nothing from the result. The mismatch shows up
/// later, when the two sides' keys don't agree.
pub fn decapsulate(
    params: ParameterSet,
    decapsulation_key: &[u8; SEED_LEN],
    ciphertext: &[u8],
) -> Result<Zeroizing<[u8; SHARED_KEY_LEN]>, Error> {
    match params {
        ParameterSet::MlKem512 => {
            decapsulate_with::<ml_kem::MlKem512>(decapsulation_key, ciphertext)
        }
        ParameterSet::MlKem768 => {
            decapsulate_with::<ml_kem::MlKem768>(decapsulation_key, ciphertext)
        }
        ParameterSet::MlKem1024 => {
            decapsulate_with::<ml_kem::MlKem1024>(decapsulation_key, ciphertext)
        }
    }
}

fn encapsulation_key<K: FromSeed<SeedSize = U64>>(seed: &[u8; SEED_LEN]) -> Vec<u8> {
    let (_, ek) = K::from_seed(seed.into());
    ek.to_bytes().to_vec()
}

/// Checks the length, then runs the FIPS 203 section 7.2 modulus check.
fn parse_encapsulation_key<K: Kem>(ek: &[u8]) -> Result<K::EncapsulationKey, Error> {
    let ek = Key::<K::EncapsulationKey>::try_from(ek).map_err(|_| Error::EncapsulationKey)?;
    K::EncapsulationKey::new(&ek).map_err(|_| Error::EncapsulationKey)
}

fn encapsulate_with<K: Kem<SharedKeySize = U32>>(ek: &[u8]) -> Result<Encapsulated, Error> {
    let (ciphertext, shared_key) = parse_encapsulation_key::<K>(ek)?.encapsulate();
    Ok(Encapsulated {
        ciphertext: ciphertext.to_vec(),
        shared_key: Zeroizing::new(shared_key.into()),
    })
}

fn decapsulate_with<K>(
    seed: &[u8; SEED_LEN],
    ciphertext: &[u8],
) -> Result<Zeroizing<[u8; SHARED_KEY_LEN]>, Error>
where
    K: FromSeed<SeedSize = U64> + Kem<SharedKeySize = U32>,
    K::DecapsulationKey: Decapsulate,
{
    let (dk, _) = K::from_seed(seed.into());
    let shared_key = dk
        .decapsulate_slice(ciphertext)
        .map_err(|_| Error::CiphertextLength)?;
    Ok(Zeroizing::new(shared_key.into()))
}
