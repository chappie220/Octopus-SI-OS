use jni::{
    JNIEnv,
    objects::{JClass, JString},
    sys::{jlong, jstring},
};
use octopus_client::{App, surface};
use std::{
    collections::HashMap,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicI64, Ordering},
    },
};

static NEXT: AtomicI64 = AtomicI64::new(1);
static APPS: LazyLock<Mutex<HashMap<i64, std::sync::Arc<Mutex<App>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_open(_: JNIEnv, _: JClass) -> jlong {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    APPS.lock().unwrap().insert(id, Default::default());
    id
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_close(_: JNIEnv, _: JClass, id: jlong) {
    APPS.lock().unwrap().remove(&id);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_document(
    env: JNIEnv,
    _: JClass,
) -> jstring {
    env.new_string(surface::document())
        .map_or(std::ptr::null_mut(), JString::into_raw)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_octopus_OctopusActivity_dispatch(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    payload: JString,
    locale: JString,
) -> jstring {
    let app = APPS.lock().unwrap().get(&id).cloned();
    let (Some(app), Ok(payload), Ok(locale)) = (
        app,
        env.get_string(&payload).map(String::from),
        env.get_string(&locale).map(String::from),
    ) else {
        return std::ptr::null_mut();
    };
    let Ok(command) = serde_json::from_str(&payload) else {
        return std::ptr::null_mut();
    };
    let result = surface::respond(&mut app.lock().unwrap(), command, &locale);
    env.new_string(result.to_string())
        .map_or(std::ptr::null_mut(), JString::into_raw)
}
