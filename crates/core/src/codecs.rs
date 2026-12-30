// SPDX-License-Identifier: Apache-2.0

//! The codecs Audio Ninja decodes: symphonia's PCM, FLAC, MP3, AAC-LC,
//! Vorbis and ALAC (all pure Rust, MPL-2.0) plus Opus ([`crate::opus`]).
//! AAC comes only from symphonia's own AAC-LC decoder; the Fraunhofer FDK
//! AAC library is not used (its licence is not allowed here).

use std::sync::OnceLock;

use symphonia::core::codecs::registry::CodecRegistry;

/// The shared codec registry.
pub fn registry() -> &'static CodecRegistry {
    static REGISTRY: OnceLock<CodecRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut r = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut r);
        r.register_audio_decoder::<crate::opus::OpusDecoder>();
        r
    })
}
