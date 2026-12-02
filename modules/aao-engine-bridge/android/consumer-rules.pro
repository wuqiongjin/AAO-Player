# Keep JNI entry points and native methods from being obfuscated or stripped by R8.
-keep class com.aao.player.engine.AaoEngineNative {
    native <methods>;
}
-keep class com.aao.player.engine.AaoEngineBridgeModule {
    *;
}
