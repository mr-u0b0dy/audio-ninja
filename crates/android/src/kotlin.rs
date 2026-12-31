// SPDX-License-Identifier: Apache-2.0

//! The functions that `SpeakerCore.kt` declares.

use jni::objects::{JObject, JString};
use jni::sys::{jboolean, jint, jstring};
use jni::JNIEnv;

use crate::speaker;

/// The answer is what is wrong with `wish`, or null.
#[no_mangle]
extern "system" fn Java_io_github_mr_1u0b0dy_audioninja_SpeakerCore_start(
    mut env: JNIEnv,
    _: JObject,
    wish: JString,
) -> jstring {
    let wish: String = match env.get_string(&wish) {
        Ok(text) => text.into(),
        Err(_) => return std::ptr::null_mut(), // Kotlin has thrown
    };
    match speaker::start(&wish) {
        Ok(()) => std::ptr::null_mut(),
        Err(why) => text(&env, &why),
    }
}

#[no_mangle]
extern "system" fn Java_io_github_mr_1u0b0dy_audioninja_SpeakerCore_stop(_: JNIEnv, _: JObject) {
    speaker::stop();
}

#[no_mangle]
extern "system" fn Java_io_github_mr_1u0b0dy_audioninja_SpeakerCore_mute(
    _: JNIEnv,
    _: JObject,
    muted: jboolean,
) {
    speaker::set_muted(muted != 0);
}

/// `latency_ms` is -1 if nobody has set one.
#[no_mangle]
extern "system" fn Java_io_github_mr_1u0b0dy_audioninja_SpeakerCore_outputChanged(
    _: JNIEnv,
    _: JObject,
    bluetooth: jboolean,
    latency_ms: jint,
) {
    speaker::output_changed(bluetooth != 0, u32::try_from(latency_ms).ok());
}

#[no_mangle]
extern "system" fn Java_io_github_mr_1u0b0dy_audioninja_SpeakerCore_status(
    env: JNIEnv,
    _: JObject,
) -> jstring {
    text(&env, &speaker::status())
}

fn text(env: &JNIEnv, text: &str) -> jstring {
    env.new_string(text)
        .map_or(std::ptr::null_mut(), JString::into_raw)
}
