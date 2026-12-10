use ml_kem_demo::{
    Error, ParameterSet, SEED_LEN, SHARED_KEY_LEN, decapsulate, encapsulate, generate,
};

#[test]
fn both_sides_get_the_same_key() {
    for params in ParameterSet::ALL {
        let pair = generate(params).unwrap();
        let sent = encapsulate(params, &pair.encapsulation_key).unwrap();
        let received = decapsulate(params, &pair.decapsulation_key, &sent.ciphertext).unwrap();
        assert_eq!(*sent.shared_key, *received, "{params:?}");
    }
}

#[test]
fn sizes_match_fips_203_table_3() {
    for params in ParameterSet::ALL {
        let pair = generate(params).unwrap();
        let sent = encapsulate(params, &pair.encapsulation_key).unwrap();
        assert_eq!(pair.encapsulation_key.len(), params.encapsulation_key_len());
        assert_eq!(pair.decapsulation_key.len(), SEED_LEN);
        assert_eq!(sent.ciphertext.len(), params.ciphertext_len());
        assert_eq!(sent.shared_key.len(), SHARED_KEY_LEN);
    }
}

// Fresh randomness each call: two key pairs, or two encapsulations to one key, never match.
#[test]
fn every_call_is_fresh() {
    for params in ParameterSet::ALL {
        let (a, b) = (generate(params).unwrap(), generate(params).unwrap());
        assert_ne!(*a.decapsulation_key, *b.decapsulation_key);
        assert_ne!(a.encapsulation_key, b.encapsulation_key);

        let first = encapsulate(params, &a.encapsulation_key).unwrap();
        let second = encapsulate(params, &a.encapsulation_key).unwrap();
        assert_ne!(first.ciphertext, second.ciphertext);
        assert_ne!(*first.shared_key, *second.shared_key);
    }
}

#[test]
fn wrong_lengths_are_rejected() {
    for params in ParameterSet::ALL {
        let pair = generate(params).unwrap();
        let sent = encapsulate(params, &pair.encapsulation_key).unwrap();

        let ek = &pair.encapsulation_key;
        assert_eq!(
            encapsulate(params, &ek[1..]).err(),
            Some(Error::EncapsulationKey)
        );
        assert_eq!(
            encapsulate(params, &[ek, &[0][..]].concat()).err(),
            Some(Error::EncapsulationKey)
        );

        let (dk, ct) = (&pair.decapsulation_key, &sent.ciphertext);
        assert_eq!(
            decapsulate(params, dk, &ct[1..]).err(),
            Some(Error::CiphertextLength)
        );
        assert_eq!(
            decapsulate(params, dk, &[ct, &[0][..]].concat()).err(),
            Some(Error::CiphertextLength)
        );
    }
}

// Keys and ciphertexts of one parameter set have the wrong length for the others (ML-KEM-1024's
// ciphertext and encapsulation key are both 1568 bytes, but never interchangeable).
#[test]
fn parameter_sets_do_not_mix() {
    let pair = generate(ParameterSet::MlKem768).unwrap();
    for other in [ParameterSet::MlKem512, ParameterSet::MlKem1024] {
        assert_eq!(
            encapsulate(other, &pair.encapsulation_key).err(),
            Some(Error::EncapsulationKey)
        );
    }
}

// FIPS 203 section 7.2: every 12-bit coefficient of the encapsulation key must be below
// q = 3329. Setting the first coefficient to 0xFFF must fail the modulus check.
#[test]
fn unreduced_encapsulation_key_is_rejected() {
    for params in ParameterSet::ALL {
        let mut ek = generate(params).unwrap().encapsulation_key;
        ek[0] = 0xFF;
        ek[1] |= 0x0F;
        assert_eq!(
            encapsulate(params, &ek).err(),
            Some(Error::EncapsulationKey),
            "{params:?}"
        );
    }
}

// Implicit rejection: a modified ciphertext or the wrong decapsulation key gives a different
// key, not an error. Bits are flipped at the start, middle and end of the ciphertext.
#[test]
fn tampered_ciphertext_or_wrong_key_gives_a_different_key() {
    for params in ParameterSet::ALL {
        let pair = generate(params).unwrap();
        let sent = encapsulate(params, &pair.encapsulation_key).unwrap();
        let len = sent.ciphertext.len();

        for (byte, bit) in [(0, 0), (len / 2, 3), (len - 1, 7)] {
            let mut ct = sent.ciphertext.clone();
            ct[byte] ^= 1 << bit;
            let got = decapsulate(params, &pair.decapsulation_key, &ct).unwrap();
            assert_ne!(*got, *sent.shared_key, "{params:?} byte {byte} bit {bit}");
        }

        let other = generate(params).unwrap();
        let got = decapsulate(params, &other.decapsulation_key, &sent.ciphertext).unwrap();
        assert_ne!(*got, *sent.shared_key, "{params:?} wrong key");
    }
}
