import { readFileSync } from 'node:fs';
import { join } from 'node:path';

// 静态契约检查：防止双端桥接层在重构中被误删。这不是运行时冒烟——
// Kotlin↔Rust 的真机调用与 Swift↔Rust 的 macOS 调用仍须按票 01 验收清单实跑。
const repoRoot = join(__dirname, '..');
const read = (relative: string) => readFileSync(join(repoRoot, relative), 'utf8');

describe('native bridge static contract', () => {
  it('Kotlin bridge loads libaao_engine.so and forwards to JNI', () => {
    const native = read('modules/aao-engine-bridge/android/src/main/java/com/aao/player/engine/AaoEngineNative.kt');
    const module = read('modules/aao-engine-bridge/android/src/main/java/com/aao/player/engine/AaoEngineBridgeModule.kt');

    expect(native).toContain('System.loadLibrary("aao_engine")');
    expect(native).toContain('external fun nativeGetVersion(): String');
    expect(module).toContain('AaoEngineNative.nativeGetVersion()');
  });

  it('Rust declares the JNI export used by Kotlin', () => {
    const android = read('engine/aao-engine/src/android.rs');
    const header = read('engine/aao-engine/include/aao_engine.h');

    expect(android).toContain('Java_com_aao_player_engine_AaoEngineNative_nativeGetVersion');
    expect(header).toContain('aao_engine_version');
  });

  it('Swift bridge calls the C ABI version export', () => {
    const swift = read('modules/aao-engine-bridge/ios/AaoEngineBridge/AaoEngineBridgeModule.swift');
    const podspec = read('modules/aao-engine-bridge/ios/AaoEngineBridge.podspec');

    expect(swift).toContain('aao_engine_version()');
    expect(podspec).toContain('AaoEngine.xcframework');
  });
});
