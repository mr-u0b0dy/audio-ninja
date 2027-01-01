// SPDX-License-Identifier: Apache-2.0

//! Read a SOFA file and say what is in it. With more words, write it as the
//! small file that Audio Ninja keeps ears in, with a name and its terms.
//!
//! The ears that are included were made with it: see
//! `crates/core/src/hrtf/ears/README.md`.

use audio_ninja::hrtf::Ears;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let Some(from) = args.next() else {
        anyhow::bail!("usage: make_ears FILE.sofa [OUT.ears NAME TERMS]");
    };
    let started = std::time::Instant::now();
    let ears = Ears::from_sofa(&std::fs::read(&from)?)?;
    println!("{:?} in {:.2?}", ears.about(), started.elapsed());
    for azimuth in [0.0, 30.0, 90.0, 110.0, 180.0, -30.0, -90.0] {
        let r = ears.towards(azimuth, 0.0);
        let level = |ear: usize, hz: f32| r.level_db[ear][(hz / 187.5) as usize];
        println!(
            "{azimuth:>5}°: right ear {:+4.0} µs; 1, 4 and 8 kHz left {:+5.1} {:+5.1} {:+5.1} dB, right {:+5.1} {:+5.1} {:+5.1} dB",
            r.itd_us,
            level(0, 1e3), level(0, 4e3), level(0, 8e3),
            level(1, 1e3), level(1, 4e3), level(1, 8e3),
        );
    }
    if let (Some(to), Some(name), Some(terms)) = (args.next(), args.next(), args.next()) {
        std::fs::write(&to, ears.named(&name, &terms).to_bytes())?;
    }
    Ok(())
}
