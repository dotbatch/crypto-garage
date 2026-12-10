# ml-kem

Generates ML-KEM key pairs and encapsulates and decapsulates shared keys for ML-KEM-512, 768
and 1024.

## Goal

The first part of the ML-KEM explorer: a small crate with a byte-oriented API over a vetted
ML-KEM implementation, so the browser demo and the benchmarks can show key generation,
encapsulation and decapsulation for all three parameter sets, and the sizes each one sends.

## Standard

| Primitive | Standard | Library | Vectors |
|---|---|---|---|
| ML-KEM-512, ML-KEM-768, ML-KEM-1024 | FIPS 203 (August 2024) | `ml-kem` 0.3.7 (RustCrypto) | ACVP `ML-KEM-keyGen-FIPS203` and `ML-KEM-encapDecap-FIPS203`, every case |
| Randomness | OS CSPRNG | `getrandom` 0.4.3 | n/a |

Sizes in bytes (FIPS 203, table 3). The shared key is 32 bytes for every set:

| Parameter set | Category | Encapsulation key | Ciphertext | Decapsulation key (seed) |
|---|---|---|---|---|
| ML-KEM-512 | 1 | 800 | 768 | 64 |
| ML-KEM-768 | 3 | 1184 | 1088 | 64 |
| ML-KEM-1024 | 5 | 1568 | 1568 | 64 |

The decapsulation key is stored as its 64-byte seed `d || z` (FIPS 203 section 7.1), not the
1632 to 3168-byte expanded form. The seed is smaller, the same size for every set, and always
gives a valid key. The expanded form is recomputed from it at each decapsulation.

### Why RustCrypto `ml-kem`

The candidates were RustCrypto's `ml-kem` and `aws-lc-rs`. AWS-LC has a FIPS 140-3 validated
module and is faster, but it is C and assembly behind a Rust binding: it needs a C toolchain to
build, and targeting `wasm32-unknown-unknown` means cross-compiling that C. The browser demo
(FAM-53) needs that target. `ml-kem` is pure Rust with no `unsafe` code, builds for Wasm the same
way the AEAD crates do (with `getrandom`'s `wasm_js` backend), and comes from the same project as
the AEAD ciphers here. It is not FIPS validated, which doesn't matter for a demo. The
known-answer tests in `src/known_answers.rs` check it against every case of NIST's ACVP vectors.

## Threat model

- Assets: the shared key, and the decapsulation key it is recovered with.
- Attacker: sees the encapsulation key and the ciphertext. Can modify the ciphertext or replace
  the encapsulation key in transit. Has, or may later have, a quantum computer.
- In scope: recovering the shared key from public values (the IND-CCA2 security of ML-KEM),
  including chosen-ciphertext attacks against decapsulation. Malformed encapsulation keys are
  rejected by the FIPS 203 section 7.2 modulus check.
- Out of scope: authentication. ML-KEM alone does not prove who sent the encapsulation key or
  the ciphertext, so a man-in-the-middle can swap them. A protocol needs signatures or a
  pre-shared identity for that. Also out of scope: side channels and a compromised host.

## How to run

From the repo root:

```sh
cargo test -p ml-kem-demo
cargo clippy -p ml-kem-demo --all-targets -- -D warnings
```

## How it breaks

- **Tampered ciphertext:** decapsulation does not fail. ML-KEM's implicit rejection (FIPS 203
  algorithm 18) returns a pseudorandom key derived from the secret `z` instead, so an attacker
  who sends modified ciphertexts learns nothing from whether decapsulation "worked". The two
  sides end up with different keys, and the first message authenticated with the shared key
  fails. `tampered_ciphertext_or_wrong_key_gives_a_different_key` in `tests/round_trip.rs` flips
  bits at the start, middle and end of the ciphertext, and also decapsulates with the wrong key.
  `decapsulation_with_implicit_rejection` in `src/known_answers.rs` checks that NIST's modified
  ciphertexts give exactly the expected rejection key, not an error.
- **Malformed encapsulation key:** a key whose 12-bit coefficients aren't all below q = 3329 is
  rejected (`unreduced_encapsulation_key_is_rejected`, and NIST's cases in
  `encapsulation_key_check`).
- **Wrong lengths or mixed parameter sets:** rejected with an error
  (`wrong_lengths_are_rejected`, `parameter_sets_do_not_mix`).
- **Reused encapsulation randomness:** the 32-byte message `m` that encapsulation encrypts
  determines the shared key. The crate never lets a caller choose it; `ml-kem` draws it from
  the OS CSPRNG on every call, and panics if the OS generator fails rather than continuing with
  bad randomness.

## Limitations

- Not audited. The crate is a thin wrapper; ML-KEM is RustCrypto's.
- Encapsulation and decapsulation known-answer tests call `ml-kem` directly for two inputs the
  public API refuses on purpose: a fixed message `m`, and decapsulation keys in the expanded form
  NIST's vectors use. Key generation and the encapsulation key check go through this crate's code.
- The caller owns the decapsulation key seed and the shared key. Both are zeroized when the
  returned values are dropped, but copies the caller makes are not.
- Constant-time behavior is whatever `ml-kem` provides on each target.
- No hybrid mode. Deployed protocols pair ML-KEM with X25519 (as in TLS `X25519MLKEM768`) so the
  connection stays secure if either one is broken. The benchmarks in FAM-52 compare the two.
