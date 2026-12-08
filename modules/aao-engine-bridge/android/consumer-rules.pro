# Keep JNI entry points, callbacks, and bridge classes from being obfuscated or stripped by R8.
-keep class com.aao.player.engine.AaoEngineNative {
    *;
}
-keep class com.aao.player.engine.AaoEngineBridgeModule {
    *;
}
-keep class com.aao.player.engine.AaoGameplayView {
    *;
}
