// SPDX-License-Identifier: Apache-2.0

//! The functions that `SpeakerCore.kt` declares.

use std::sync::Mutex;

use jni::objects::{GlobalRef, JObject, JString};
use jni::sys::{jboolean, jint, jstring};
use jni::JNIEnv;

use crate::speaker;

/// The app, if it was us who told `ndk_context`.
static ATTACHED: Mutex<Option<GlobalRef>> = Mutex::new(None);

/// Says which app this is, as cpal wants to know. Tauri does it when the app opens, and a speaker
/// that starts with the phone has no window.
#[no_mangle]
extern "system" fn Java_io_github_mr_1u0b0dy_audioninja_SpeakerCore_attach(
    env: JNIEnv,
    _: JObject,
    app: JObject,
) {
    let mut attached = ATTACHED.lock().unwrap_or_else(|e| e.into_inner());
    if attached.is_some() {
        return;
    }
    let (Ok(vm), Ok(app)) = (env.get_java_vm(), env.new_global_ref(app)) else {
        return; // Java has no memory left
    };
    // SAFETY: both are valid: there is one Java machine for as long as the app runs, and `ATTACHED`
    // keeps the app's context. Tauri has not been here: `SpeakerCore.kt` sees to that.
    unsafe {
        ndk_context::initialize_android_context(
            vm.get_java_vm_pointer().cast(),
            app.as_raw().cast(),
        );
    }
    *attached = Some(app);
}

/// Before Tauri says it, which may be done once only. Nobody may ask meanwhile, so this ends the
/// speaker. Whether there was one to end.
#[no_mangle]
extern "system" fn Java_io_github_mr_1u0b0dy_audioninja_SpeakerCore_detach(
    _: JNIEnv,
    _: JObject,
) -> jboolean {
    let mut attached = ATTACHED.lock().unwrap_or_else(|e| e.into_inner());
    if attached.is_none() {
        return 0;
    }
    speaker::stop_and_wait();
    // SAFETY: `attached` says that it is there, and the speaker, which alone uses it, has ended.
    unsafe { ndk_context::release_android_context() };
    *attached = None;
    1
}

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

/// `percent` is -1 if the phone has no battery.
#[no_mangle]
extern "system" fn Java_io_github_mr_1u0b0dy_audioninja_SpeakerCore_battery(
    _: JNIEnv,
    _: JObject,
    percent: jint,
    charging: jboolean,
) {
    speaker::battery(percent, charging != 0);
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
