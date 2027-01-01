//! Known-answer tests against NIST's ACVP vectors for FIPS 203: `ML-KEM-keyGen-FIPS203` and
//! `ML-KEM-encapDecap-FIPS203`, every case of all three parameter sets.
//!
//! These live inside the crate so key generation and the encapsulation key check run through the
//! crate's own private code. Two things the public API deliberately doesn't offer are taken from
//! `ml-kem` directly: encapsulation with the vectors' fixed message `m` (callers only get random
//! ones), and decapsulation keys in the expanded form the vectors use (this crate stores seeds).

use std::sync::LazyLock;

#[allow(deprecated)] // The expanded key form, which ACVP uses.
use ml_kem::ExpandedKeyEncoding;
use ml_kem::{B32, Decapsulate, DecapsulationKey, ExpandedDecapsulationKey, FromSeed};
use vectors::acvp::{MlKemEncapDecapFile, MlKemEncapDecapTest, MlKemFunction, MlKemKeyGenFile};

use super::{
    Error, ParameterSet, SEED_LEN, encapsulate, encapsulation_key, parse_encapsulation_key,
};

static ENCAP_DECAP: LazyLock<MlKemEncapDecapFile> = LazyLock::new(|| {
    MlKemEncapDecapFile::load("acvp/ML-KEM-encapDecap-FIPS203/internalProjection.json")
});

/// Runs `$body` with `$k` naming the `ml-kem` type for `$params`. A macro rather than a generic
/// function because the methods used below belong to the concrete key types, not to a trait.
macro_rules! with_kem {
    ($params:expr, $k:ident => $body:expr) => {
        match $params {
            ParameterSet::MlKem512 => {
                type $k = ml_kem::MlKem512;
                $body
            }
            ParameterSet::MlKem768 => {
                type $k = ml_kem::MlKem768;
                $body
            }
            ParameterSet::MlKem1024 => {
                type $k = ml_kem::MlKem1024;
                $body
            }
        }
    };
}

fn parameter_set(name: &str) -> ParameterSet {
    match name {
        "ML-KEM-512" => ParameterSet::MlKem512,
        "ML-KEM-768" => ParameterSet::MlKem768,
        "ML-KEM-1024" => ParameterSet::MlKem1024,
        other => panic!("unknown parameter set {other}"),
    }
}

/// The `ML-KEM-encapDecap-FIPS203` cases of one function, with their parameter set.
fn cases(
    function: MlKemFunction,
) -> impl Iterator<Item = (ParameterSet, &'static MlKemEncapDecapTest)> {
    ENCAP_DECAP
        .cases()
        .filter(move |(group, _)| group.function == function)
        .map(|(group, test)| (parameter_set(&group.parameter_set), test))
}

/// `KeyGen_internal(d, z)`: the seed `d || z` this crate stores must give NIST's encapsulation
/// key and, expanded, NIST's decapsulation key.
#[test]
#[allow(deprecated)] // The expanded key form is deprecated in `ml-kem`; ACVP still uses it.
fn key_generation() {
    let file = MlKemKeyGenFile::load("acvp/ML-KEM-keyGen-FIPS203/internalProjection.json");
    for (group, test) in file.cases() {
        let seed: [u8; SEED_LEN] = [&test.d[..], &test.z[..]].concat().try_into().unwrap();
        let (ek, dk) = with_kem!(parameter_set(&group.parameter_set), K => {
            let (dk, _) = K::from_seed(&seed.into());
            (encapsulation_key::<K>(&seed), dk.to_expanded_bytes().to_vec())
        });
        assert_eq!(ek, *test.ek, "tcId {}: encapsulation key", test.tc_id);
        assert_eq!(dk, *test.dk, "tcId {}: decapsulation key", test.tc_id);
    }
}

/// `Encaps_internal(ek, m)`: with NIST's `m`, the ciphertext and shared key must match exactly.
#[test]
fn encapsulation() {
    for (params, test) in cases(MlKemFunction::Encapsulation) {
        let m = B32::try_from(test.m.as_deref().unwrap()).unwrap();
        let (c, k) = with_kem!(params, K => {
            let ek = parse_encapsulation_key::<K>(&test.ek).unwrap();
            let (c, k) = ek.encapsulate_deterministic(&m);
            (c.to_vec(), k.to_vec())
        });
        assert_eq!(
            c,
            test.c.as_deref().unwrap(),
            "tcId {}: ciphertext",
            test.tc_id
        );
        assert_eq!(
            k,
            test.k.as_deref().unwrap(),
            "tcId {}: shared key",
            test.tc_id
        );
    }
}

/// `Decaps(dk, c)`. Half the cases use a modified ciphertext. Those must not return an error:
/// decapsulation must succeed and give NIST's expected implicit-rejection key `J(z || c)`
/// (FIPS 203 algorithm 18), so an attacker can't tell from the result that the change was noticed.
#[test]
#[allow(deprecated)] // ACVP gives expanded decapsulation keys, not seeds.
fn decapsulation_with_implicit_rejection() {
    let mut modified = 0;
    for (params, test) in cases(MlKemFunction::Decapsulation) {
        let c = test.c.as_deref().unwrap();
        let k = with_kem!(params, K => {
            let dk = ExpandedDecapsulationKey::<K>::try_from(&test.dk[..]).unwrap();
            let dk = DecapsulationKey::<K>::from_expanded(&dk).unwrap();
            dk.decapsulate_slice(c)
                .unwrap_or_else(|_| panic!("tcId {}: decapsulation returned an error", test.tc_id))
                .to_vec()
        });
        assert_eq!(
            k,
            test.k.as_deref().unwrap(),
            "tcId {}: shared key",
            test.tc_id
        );
        if test.reason.as_deref() == Some("modified ciphertext") {
            modified += 1;
        }
    }
    assert!(modified > 0, "no modified-ciphertext cases ran");
}

/// FIPS 203 section 7.2: this crate's `encapsulate` must accept the valid keys and reject, with
/// `Error::EncapsulationKey`, the ones with a coefficient not reduced modulo q.
#[test]
fn encapsulation_key_check() {
    for (params, test) in cases(MlKemFunction::EncapsulationKeyCheck) {
        let result = encapsulate(params, &test.ek).map(|_| ());
        let expected = if test.test_passed.unwrap() {
            Ok(())
        } else {
            Err(Error::EncapsulationKey)
        };
        assert_eq!(result, expected, "tcId {} ({:?})", test.tc_id, test.reason);
    }
}

/// FIPS 203 section 7.3: an expanded decapsulation key whose stored hash `H(ek)` was modified
/// must be rejected. This crate never accepts expanded keys, so this checks `ml-kem` alone.
#[test]
#[allow(deprecated)] // ACVP gives expanded decapsulation keys, not seeds.
fn decapsulation_key_check() {
    for (params, test) in cases(MlKemFunction::DecapsulationKeyCheck) {
        let accepted = with_kem!(params, K => {
            let dk = ExpandedDecapsulationKey::<K>::try_from(&test.dk[..]).unwrap();
            DecapsulationKey::<K>::from_expanded(&dk).is_ok()
        });
        assert_eq!(
            accepted,
            test.test_passed.unwrap(),
            "tcId {} ({:?})",
            test.tc_id,
            test.reason
        );
    }
}
