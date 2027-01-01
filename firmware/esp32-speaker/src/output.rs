// SPDX-License-Identifier: Apache-2.0

//! The I2S output.
//!
//! The chip plays [`BUFFERS`] buffers round and round. When it is done with one, it says which, and the time is taken on
//! the spot. That buffer's next turn starts when the others have played, which is known to the microsecond, so what goes
//! into it can be chosen by the moment it will be heard.

use anyhow::Result;
use audio_ninja_board_speaker::settings::Pins;
use audio_ninja_board_speaker::Frame;

use crate::now_ns;

/// Frames in a buffer: 5 ms at 48 kHz.
pub const FRAMES: usize = 240;
pub const BUFFERS: usize = 6;
/// What the daemon is told: the time from filling a buffer until it is heard, at the slowest rate, rounded up.
pub const LATENCY_MS: u16 = 40;
/// A buffer whose turn comes sooner isn't touched any more.
const MARGIN_NS: i64 = 500_000;

/// The time from when a buffer was done until its next turn starts.
fn round_ns(rate: u32) -> i64 {
    (FRAMES * (BUFFERS - 1)) as i64 * 1_000_000_000 / i64::from(rate)
}

#[cfg(not(feature = "emulator"))]
pub use i2s::Output;
#[cfg(feature = "emulator")]
pub use nowhere::Output;

#[cfg(not(feature = "emulator"))]
mod i2s {
    use super::*;
    use esp_idf_svc::sys::{self, esp};

    /// Each side goes out as 32 bits, which every DAC and amplifier takes: 64 clocks a frame.
    type Slot = [i32; 2];

    /// A buffer that has played, and when.
    #[derive(Clone, Copy)]
    struct Done {
        buffer: *mut Slot,
        at_us: i64,
    }

    pub struct Output {
        channel: sys::i2s_chan_handle_t,
        done: sys::QueueHandle_t,
        rate: u32,
    }

    // SAFETY: the driver and the queue can be used from any thread.
    unsafe impl Send for Output {}

    /// Runs in the interrupt.
    #[link_section = ".iram1.audio_ninja_sent"]
    unsafe extern "C" fn sent(
        _: sys::i2s_chan_handle_t,
        event: *mut sys::i2s_event_data_t,
        queue: *mut core::ffi::c_void,
    ) -> bool {
        let done = Done {
            buffer: (*event).dma_buf.cast(),
            at_us: sys::esp_timer_get_time(),
        };
        let mut woken = 0;
        // If the queue is full, nobody has filled buffers for a while. They are silent then.
        sys::xQueueGenericSendFromISR(queue.cast(), (&raw const done).cast(), &mut woken, 0);
        woken != 0
    }

    fn clock(rate: u32) -> sys::i2s_std_clk_config_t {
        sys::i2s_std_clk_config_t {
            sample_rate_hz: rate,
            clk_src: sys::soc_periph_i2s_clk_src_t_I2S_CLK_SRC_DEFAULT,
            mclk_multiple: sys::i2s_mclk_multiple_t_I2S_MCLK_MULTIPLE_256,
            ..Default::default()
        }
    }

    impl Output {
        pub fn open(pins: &Pins, rate: u32) -> Result<Self> {
            let config = sys::i2s_chan_config_t {
                id: sys::i2s_port_t_I2S_NUM_0,
                role: sys::i2s_role_t_I2S_ROLE_MASTER,
                dma_desc_num: BUFFERS as u32,
                dma_frame_num: FRAMES as u32,
                // Silence, unless somebody fills the buffer again.
                __bindgen_anon_1: sys::i2s_chan_config_t__bindgen_ty_1 {
                    auto_clear_after_cb: false,
                },
                auto_clear_before_cb: true,
                ..Default::default()
            };
            let mut channel = core::ptr::null_mut();
            // SAFETY: the configurations live until the calls return, the callback and the queue as long as the channel.
            unsafe {
                esp!(sys::i2s_new_channel(
                    &config,
                    &mut channel,
                    core::ptr::null_mut()
                ))?;
                let wide = sys::i2s_data_bit_width_t_I2S_DATA_BIT_WIDTH_32BIT;
                let unused = sys::gpio_num_t_GPIO_NUM_NC;
                let std = sys::i2s_std_config_t {
                    clk_cfg: clock(rate),
                    slot_cfg: sys::i2s_std_slot_config_t {
                        data_bit_width: wide,
                        slot_bit_width: sys::i2s_slot_bit_width_t_I2S_SLOT_BIT_WIDTH_AUTO,
                        slot_mode: sys::i2s_slot_mode_t_I2S_SLOT_MODE_STEREO,
                        slot_mask: sys::i2s_std_slot_mask_t_I2S_STD_SLOT_BOTH,
                        ws_width: wide,
                        ws_pol: false,
                        // Philips: the sound starts one clock after the side changes.
                        bit_shift: true,
                        #[cfg(esp32)]
                        msb_right: false,
                        #[cfg(not(esp32))]
                        left_align: true,
                        #[cfg(not(esp32))]
                        big_endian: false,
                        #[cfg(not(esp32))]
                        bit_order_lsb: false,
                    },
                    gpio_cfg: sys::i2s_std_gpio_config_t {
                        mclk: unused,
                        bclk: pins.bclk.into(),
                        ws: pins.ws.into(),
                        dout: pins.data.into(),
                        din: unused,
                        ..Default::default()
                    },
                };
                esp!(sys::i2s_channel_init_std_mode(channel, &std))?;
                let done = sys::xQueueGenericCreate(BUFFERS as u32, size_of::<Done>() as u32, 0);
                anyhow::ensure!(!done.is_null(), "no memory for the output");
                let callbacks = sys::i2s_event_callbacks_t {
                    on_sent: Some(sent),
                    ..Default::default()
                };
                esp!(sys::i2s_channel_register_event_callback(
                    channel,
                    &callbacks,
                    done.cast()
                ))?;
                esp!(sys::i2s_channel_enable(channel))?;
                Ok(Self {
                    channel,
                    done,
                    rate,
                })
            }
        }

        pub fn set_rate(&mut self, rate: u32) -> Result<()> {
            // SAFETY: as in `open`. Between disable and enable no interrupt comes, so the queue stays empty.
            unsafe {
                esp!(sys::i2s_channel_disable(self.channel))?;
                esp!(sys::i2s_channel_reconfig_std_clock(
                    self.channel,
                    &clock(rate)
                ))?;
                sys::xQueueGenericReset(self.done, 0);
                esp!(sys::i2s_channel_enable(self.channel))?;
            }
            self.rate = rate;
            Ok(())
        }

        /// Wait for the next buffer that is done, and let `fill` say what it plays when its turn comes again, which it
        /// is told. False if that was too late.
        pub fn next(&mut self, fill: impl FnOnce(&mut [Frame], i64)) -> bool {
            let mut done = core::mem::MaybeUninit::<Done>::uninit();
            // SAFETY: the queue has items of this type, and a successful call writes one.
            let done = unsafe {
                if sys::xQueueReceive(self.done, done.as_mut_ptr().cast(), 1_000) == 0 {
                    return false;
                }
                done.assume_init()
            };
            let heard = done.at_us * 1_000 + round_ns(self.rate);
            let mut frames = [[0; 2]; FRAMES];
            fill(&mut frames, heard);
            if now_ns() + MARGIN_NS > heard {
                return false;
            }
            for (i, frame) in frames.iter().enumerate() {
                // SAFETY: a buffer has FRAMES slots, and the chip doesn't read this one before `heard`.
                unsafe { done.buffer.add(i).write(frame.map(|x| i32::from(x) << 16)) };
            }
            true
        }
    }
}

#[cfg(feature = "emulator")]
mod nowhere {
    use super::*;
    use std::time::Duration;

    /// Takes sound at the speed of a real output.
    pub struct Output {
        done_ns: i64,
        rate: u32,
    }

    impl Output {
        pub fn open(_: &Pins, rate: u32) -> Result<Self> {
            let done_ns = now_ns();
            Ok(Self { done_ns, rate })
        }

        pub fn set_rate(&mut self, rate: u32) -> Result<()> {
            *self = Self {
                done_ns: now_ns(),
                rate,
            };
            Ok(())
        }

        pub fn next(&mut self, fill: impl FnOnce(&mut [Frame], i64)) -> bool {
            // Like the real one, it knows no more than a round of buffers.
            self.done_ns = self.done_ns.max(now_ns() - round_ns(self.rate));
            self.done_ns += FRAMES as i64 * 1_000_000_000 / i64::from(self.rate);
            while now_ns() < self.done_ns {
                std::thread::sleep(Duration::from_millis(1));
            }
            let heard = self.done_ns + round_ns(self.rate);
            fill(&mut [[0; 2]; FRAMES], heard);
            now_ns() + MARGIN_NS <= heard
        }
    }
}
