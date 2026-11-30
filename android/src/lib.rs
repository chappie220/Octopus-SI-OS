use std::collections::HashMap;
use std::sync::{
    LazyLock, Mutex,
    atomic::{AtomicI64, Ordering},
};

use jni::{
    JNIEnv,
    objects::{JClass, JString},
    sys::{jboolean, jlong, jstring},
};
use octopus_client::{App, Language};
use serde::Serialize;

static NEXT: AtomicI64 = AtomicI64::new(1);
static ACTIVITIES: LazyLock<Mutex<HashMap<i64, App>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_open(
    _env: JNIEnv,
    _class: JClass,
) -> jlong {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    ACTIVITIES
        .lock()
        .expect("activity lock")
        .insert(id, App::default());
    id
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_close(
    _env: JNIEnv,
    _class: JClass,
    id: jlong,
) {
    ACTIVITIES.lock().expect("activity lock").remove(&id);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_frame(
    env: JNIEnv,
    _class: JClass,
    id: jlong,
) -> jstring {
    let activities = ACTIVITIES.lock().expect("activity lock");
    activities
        .get(&id)
        .map_or(std::ptr::null_mut(), |app| encode(&env, app.frame()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_localize(
    mut env: JNIEnv,
    _class: JClass,
    id: jlong,
    tag: JString,
) -> jstring {
    let Ok(tag) = env.get_string(&tag).map(String::from) else {
        return std::ptr::null_mut();
    };
    let mut activities = ACTIVITIES.lock().expect("activity lock");
    activities.get_mut(&id).map_or(std::ptr::null_mut(), |app| {
        app.set_language(Language::from_tag(&tag));
        encode(&env, app.frame())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_translate(
    mut env: JNIEnv,
    _class: JClass,
    tag: JString,
    english: JString,
) -> jstring {
    let Ok(tag) = env.get_string(&tag).map(String::from) else {
        return std::ptr::null_mut();
    };
    let Ok(english) = env.get_string(&english).map(String::from) else {
        return std::ptr::null_mut();
    };
    env.new_string(Language::from_tag(&tag).text(&english))
        .map_or(std::ptr::null_mut(), JString::into_raw)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_event(
    mut env: JNIEnv,
    _class: JClass,
    id: jlong,
    event: JString,
    fields: JString,
) -> jstring {
    let Ok(name) = env.get_string(&event).map(String::from) else {
        return std::ptr::null_mut();
    };
    let Ok(json) = env.get_string(&fields).map(String::from) else {
        return std::ptr::null_mut();
    };
    let Ok(fields) = serde_json::from_str(&json) else {
        return std::ptr::null_mut();
    };
    let mut activities = ACTIVITIES.lock().expect("activity lock");
    activities.get_mut(&id).map_or(std::ptr::null_mut(), |app| {
        encode(&env, app.operation(&name, fields))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_fetch(
    _env: JNIEnv,
    _class: JClass,
    id: jlong,
) -> jboolean {
    let request = ACTIVITIES
        .lock()
        .expect("activity lock")
        .get_mut(&id)
        .and_then(App::take_request);
    let Some(request) = request else { return 0 };
    let reply = request.run();
    let mut activities = ACTIVITIES.lock().expect("activity lock");
    activities
        .get_mut(&id)
        .map_or(0, |app| u8::from(app.finish(reply)))
}

fn encode(env: &JNIEnv, value: impl Serialize) -> jstring {
    serde_json::to_string(&value)
        .ok()
        .and_then(|value| env.new_string(value).ok())
        .map_or(std::ptr::null_mut(), JString::into_raw)
}

mod markdown;

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_markdown(
    mut env: JNIEnv,
    _class: JClass,
    source: JString,
) -> jstring {
    let Ok(source) = env.get_string(&source).map(String::from) else {
        return std::ptr::null_mut();
    };
    env.new_string(markdown::render(&source))
        .map_or(std::ptr::null_mut(), JString::into_raw)
}
