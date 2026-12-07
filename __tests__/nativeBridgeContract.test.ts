import { readFileSync } from 'node:fs';
import { join } from 'node:path';

// 静态契约检查：防止双端桥接层在重构中被误删。这不是运行时冒烟——
// Kotlin↔Rust 的真机调用与 Swift↔Rust 的 macOS 调用仍须按验收清单在真机/macOS CI 实跑。
const repoRoot = join(__dirname, '..');
const read = (relative: string) => readFileSync(join(repoRoot, relative), 'utf8');

describe('native bridge static contract', () => {
  it('Kotlin bridge loads libaao_engine.so and forwards version + audio JNI calls', () => {
    const native = read('modules/aao-engine-bridge/android/src/main/java/com/aao/player/engine/AaoEngineNative.kt');
    const module = read('modules/aao-engine-bridge/android/src/main/java/com/aao/player/engine/AaoEngineBridgeModule.kt');

    expect(native).toContain('System.loadLibrary("aao_engine")');
    expect(native).toContain('external fun nativeGetVersion(): String');
    expect(native).toContain('external fun nativeAudioStart(): Int');
    expect(native).toContain('external fun nativeAudioTriggerKeySound(id: Int, gain: Float): Int');
    expect(native).toContain('external fun nativeAudioLoadKeySound(id: Int, path: String): Int');
    expect(native).toContain('external fun nativeAudioLoadBgm(path: String): Double');
    expect(native).toContain('external fun nativeAudioGetStatusJson(): String');
    expect(module).toContain('AaoEngineNative.nativeGetVersion()');
    expect(module).toContain('AaoEngineNative.nativeAudioStart()');
    expect(module).toContain('AsyncFunction("audioLoadKeySound")');
    expect(module).toContain('AsyncFunction("audioLoadBgm")');
    expect(module).toContain('AaoEngineNative.nativeAudioGetStatusJson()');
  });

  it('Rust declares the JNI exports and C ABI headers used by Kotlin and Swift', () => {
    const android = read('engine/aao-engine/src/android.rs');
    const header = read('engine/aao-engine/include/aao_engine.h');

    expect(android).toContain('Java_com_aao_player_engine_AaoEngineNative_nativeGetVersion');
    expect(android).toContain('Java_com_aao_player_engine_AaoEngineNative_nativeAudioStart');
    expect(android).toContain('Java_com_aao_player_engine_AaoEngineNative_nativeAudioTriggerKeySound');
    expect(android).toContain('Java_com_aao_player_engine_AaoEngineNative_nativeAudioLoadKeySound');
    expect(android).toContain('Java_com_aao_player_engine_AaoEngineNative_nativeAudioLoadBgm');
    expect(android).toContain('Java_com_aao_player_engine_AaoEngineNative_nativeAudioGetStatusJson');
    expect(header).toContain('aao_engine_version');
    expect(header).toContain('aao_audio_start');
    expect(header).toContain('aao_audio_trigger_key_sound');
    expect(header).toContain('aao_audio_load_key_sound');
    expect(header).toContain('aao_audio_load_bgm');
    expect(header).toContain('aao_audio_status_json');
    expect(header).toContain('aao_audio_ios_interruption');
    expect(header).toContain('aao_audio_ios_route_change');
  });

  it('Swift bridge calls C ABI exports, manages AVAudioSession, and links Apple audio frameworks', () => {
    const swift = read('modules/aao-engine-bridge/ios/AaoEngineBridge/AaoEngineBridgeModule.swift');
    const podspec = read('modules/aao-engine-bridge/ios/AaoEngineBridge.podspec');

    expect(swift).toContain('aao_engine_version()');
    expect(swift).toContain('aao_audio_start()');
    expect(swift).toContain('AsyncFunction("audioLoadKeySound")');
    expect(swift).toContain('aao_audio_load_key_sound');
    expect(swift).toContain('AsyncFunction("audioLoadBgm")');
    expect(swift).toContain('aao_audio_load_bgm');
    expect(swift).toContain('aao_audio_ios_interruption');
    expect(swift).toContain('aao_audio_ios_route_change');
    expect(swift).toContain('AVAudioSession');
    expect(podspec).toContain('AaoEngine.xcframework');
    expect(podspec).toContain('AudioToolbox');
    expect(podspec).toContain('AVFoundation');
  });
});
