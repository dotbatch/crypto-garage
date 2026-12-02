+++
title = "AEAD playground"
description = "AES-256-GCM and ChaCha20-Poly1305 side by side, and a live demo of what nonce reuse breaks."
weight = 10
template = "aead.html"

[extra]
standards = ["SP 800-38D", "RFC 8439"]
status = "live"
code = "apps/aead"
+++

The page loads a WebAssembly module built from Rust. When it starts, the module draws a random
256-bit key from your browser's `crypto.getRandomValues` and keeps it in Wasm memory; this page's
script never sees it. Each time you encrypt, the module draws a fresh random 96-bit nonce,
encrypts the message with RustCrypto's AES-256-GCM or ChaCha20-Poly1305, and appends a 16-byte
tag that covers the ciphertext and the associated data. Switching algorithm makes a new key.

Change any byte and decrypt, or edit the associated data after encrypting, and decryption fails
with no plaintext at all. That is the point of authenticated encryption: a modified message is
rejected, not decrypted into something plausible. The same code is checked in CI against the
Wycheproof test vectors for both ciphers and against every single-bit flip of the ciphertext,
tag, nonce and associated data.

The nonce-reuse toggle is deliberately broken. It encrypts two messages under one key and one
nonce, which both standards forbid. Both ciphers then XOR the two messages with the same
keystream, so XORing the two ciphertexts cancels it and leaves the XOR of the two messages,
without the key. Anyone who knows one message reads the other. For GCM it is worse: the two tags
leak the authentication key, which lets an attacker forge messages. The fix is never to reuse a
nonce: random 96-bit nonces with a key change well before 2^32 messages, a counter, or
XChaCha20-Poly1305.

### Choosing an AEAD

Both ciphers give the same guarantees, a 256-bit key and a 16-byte tag. The choice comes down to
the hardware and to compliance.

- **AES-256-GCM** is fastest where the CPU has AES and carry-less multiply instructions: AES-NI
  and PCLMULQDQ on x86, the cryptography extensions on 64-bit Arm. It is the only one of the two
  that NIST approves, so a FIPS 140 validated module has to use it (NIST SP 800-38D).
- **ChaCha20-Poly1305** uses only 32-bit additions, rotations and XORs, so plain software is fast
  and runs in constant time (RFC 8439). AES without hardware support is slower, and the fast
  table-based software versions leak the key through cache timing. On a microcontroller without
  an AES accelerator, or an older phone, ChaCha20-Poly1305 is the safer and usually faster choice.

Many microcontrollers have an AES block accelerator but nothing for GHASH, GCM's hash. Measure
both on the target before choosing.

### Managing nonces

Both ciphers take a 96-bit nonce that must never repeat under one key. There are three common
ways to guarantee that.

- **Random.** Draw each nonce from the OS CSPRNG, as this demo does. No state to keep, but random
  nonces can collide. NIST SP 800-38D section 8.3 caps a key at 2^32 messages with random nonces,
  where the chance of any collision is about 2^-33. Rotate the key before then.
- **Counter.** Keep a message counter per key and use it as the nonce, as TLS 1.3 does with its
  record sequence number (RFC 8446 section 5.3). No collisions while the counter only goes up, so
  far more messages fit under one key. The risk moves to the state: a device that reboots and
  restarts the counter, a restored backup, or a cloned VM reuses nonces. Two senders that share a
  key need separate counter ranges, which SP 800-38D section 8.2.1 handles with a fixed field per
  sender. Separate keys per direction are simpler.
- **XChaCha20-Poly1305.** A ChaCha20-Poly1305 variant with a 192-bit nonce. Random nonces that
  long are safe for any practical number of messages, so there is no counter to keep and no
  2^32 limit. It is in libsodium and RustCrypto but is not an RFC; the IRTF draft that described
  it expired.

If nonce reuse can't be ruled out, AES-GCM-SIV (RFC 8452) is built to survive it: a repeated
nonce reveals only whether two messages were identical, and the tag still holds. It costs a
second pass over the message.

### How much one key can encrypt

| Limit | AES-256-GCM | ChaCha20-Poly1305 |
|---|---|---|
| Longest message | 2^36 - 32 bytes, about 64 GiB (SP 800-38D section 5.2.1.1) | 2^38 - 64 bytes, about 256 GiB (RFC 8439 section 2.8) |
| Messages with random 96-bit nonces | 2^32 (SP 800-38D section 8.3) | 2^32, the same collision bound |
| Messages with counter nonces | Bounded by the analysis, not the nonce: TLS 1.3 allows 2^24.5 full-size records per key (RFC 8446 section 5.5) | No practical limit within a 64-bit counter (RFC 8446 section 5.5) |

The GCM limit for counter nonces is lower because GCM is built on a 128-bit block cipher: after
enough blocks under one key, its output starts to be distinguishable from random. TLS 1.3 sets
the limit to keep that advantage below about 2^-57, then rotates the key. ChaCha20 is not a
block cipher and has no such bound.

### References

- NIST SP 800-38D, *Recommendation for Block Cipher Modes of Operation: Galois/Counter Mode
  (GCM) and GMAC*, November 2007:
  <https://csrc.nist.gov/pubs/sp/800/38/d/final>
- RFC 8439, *ChaCha20 and Poly1305 for IETF Protocols*, June 2018:
  <https://www.rfc-editor.org/rfc/rfc8439>
- RFC 8446, *The Transport Layer Security (TLS) Protocol Version 1.3*, August 2018, sections 5.3
  and 5.5: <https://www.rfc-editor.org/rfc/rfc8446>
- RFC 8452, *AES-GCM-SIV: Nonce Misuse-Resistant Authenticated Encryption*, April 2019:
  <https://www.rfc-editor.org/rfc/rfc8452>
