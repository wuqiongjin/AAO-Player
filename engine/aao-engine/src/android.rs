use jni::JNIEnv;
use jni::objects::JClass;
use jni::sys::jstring;

/// JNI binding for `com.aao.player.engine.AaoEngineNative.nativeGetVersion()`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeGetVersion<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jstring {
    match env.new_string(crate::engine_version()) {
        Ok(output) => output.into_raw(),
        Err(_) => core::ptr::null_mut(),
    }
}
