const { withAndroidManifest, withAppBuildGradle, withInfoPlist, withXcodeProject } = require('expo/config-plugins');

/**
 * AAO Player Expo Config Plugin:
 * 1. Locks Android MainActivity to `sensorLandscape` (both left & right 180° auto-flip,
 *    compatible with phones & tablets, per ADR-0001).
 * 2. Configures Android release signing: uses `AAO_RELEASE_STORE_FILE` env keystore when
 *    provided in CI, and falls back to the debug signing config in M0 so Release APKs
 *    produced without formal release credentials remain directly installable on device.
 * 3. Embeds `.local-assets/test-media` (Bestdori test BGM / charts for tickets 03/04) under
 *    `aao-packs/test-media` in Debug builds or when `AAO_EMBED_ASSETS=1`; release builds
 *    without that switch never include it and are rejected by `check-bundled-assets`.
 */
function withSensorLandscape(config) {
  return withAndroidManifest(config, (mod) => {
    const manifest = mod.modResults;
    const applications = manifest.manifest.application ?? [];
    for (const app of applications) {
      app.$ = app.$ ?? {};
      app.$['android:appCategory'] = 'game';
      app.$['tools:targetApi'] = 'o';
      const activities = app.activity ?? [];
      for (const activity of activities) {
        if (activity.$?.['android:name'] === '.MainActivity') {
          activity.$['android:screenOrientation'] = 'sensorLandscape';
          activity.$['android:resizeableActivity'] = 'true';
        }
      }
    }
    return mod;
  });
}

function withReleaseSigning(config) {
  return withAppBuildGradle(config, (mod) => {
    let contents = mod.modResults.contents;
    if (contents.includes('AAO_RELEASE_STORE_FILE')) {
      return mod;
    }

    const releaseSigningBlock = `        release {
            if (System.getenv("AAO_RELEASE_STORE_FILE")) {
                storeFile file(System.getenv("AAO_RELEASE_STORE_FILE"))
                storePassword System.getenv("AAO_RELEASE_STORE_PASSWORD") ?: ""
                keyAlias System.getenv("AAO_RELEASE_KEY_ALIAS") ?: ""
                keyPassword System.getenv("AAO_RELEASE_KEY_PASSWORD") ?: ""
            } else {
                storeFile file('debug.keystore')
                storePassword 'android'
                keyAlias 'androiddebugkey'
                keyPassword 'android'
            }
        }`;

    contents = contents.replace(
      /(signingConfigs\s*\{[\s\S]*?debug\s*\{[\s\S]*?\}\s*\n)(\s*\})/,
      `$1${releaseSigningBlock}\n$2`
    );

    contents = contents.replace(
      /(buildTypes\s*\{[\s\S]*?\brelease\s*\{[\s\S]*?signingConfig\s+)signingConfigs\.debug/,
      '$1signingConfigs.release'
    );

    mod.modResults.contents = contents;
    return mod;
  });
}

function withBundledPackBuildPhase(config) {
  return withXcodeProject(config, (mod) => {
    const project = mod.modResults;
    const phaseName = 'AAO Bundled Packs';
    const phases = project.hash.project.objects.PBXShellScriptBuildPhase ?? {};
    const exists = Object.keys(phases).some((key) => {
      if (key.endsWith('_comment')) {
        return false;
      }
      const phase = phases[key];
      return phase && (phase.name === `"${phaseName}"` || phase.name === phaseName);
    });
    if (exists) {
      return mod;
    }

    // 构建期把 `.local-assets/packs/bundled/aao-packs` 复制进 app 资源根；
    // 素材更新不需要重新 prebuild，只要重新构建即可。
    const shellScript = [
      'set -e',
      'ROOT_DIR="${SRCROOT}/.."',
      'SRC_DIR="${ROOT_DIR}/.local-assets/packs/bundled/aao-packs"',
      'DEST_DIR="${TARGET_BUILD_DIR}/${UNLOCALIZED_RESOURCES_FOLDER_PATH}/aao-packs"',
      'if [ "${AAO_EMBED_ASSETS:-0}" = "1" ] || { [ "${CONFIGURATION:-}" = "Debug" ] && [ -d "${SRC_DIR}" ]; }; then',
      '  if [ -d "${SRC_DIR}" ]; then',
      '    rm -rf "${DEST_DIR}"',
      '    mkdir -p "$(dirname "${DEST_DIR}")"',
      '    cp -R "${SRC_DIR}" "${DEST_DIR}"',
      '    TEST_SRC="${ROOT_DIR}/.local-assets/test-media"',
      '    if { [ "${CONFIGURATION:-}" = "Debug" ] || [ "${AAO_EMBED_ASSETS:-0}" = "1" ]; } && [ -d "${TEST_SRC}" ]; then',
      '      cp -R "${TEST_SRC}" "${DEST_DIR}/test-media"',
      '      TEST_KB=$(du -sk "${TEST_SRC}" | cut -f1)',
      '      echo "+test-media-${TEST_KB}" >> "${DEST_DIR}/_bundle-version.txt"',
      '    fi',
      '  else',
      '    echo "error: AAO_EMBED_ASSETS 已开启，但 ${SRC_DIR} 不存在；先运行 assets-sync 与 materialize-packs" >&2',
      '    exit 1',
      '  fi',
      'else',
      '  rm -rf "${DEST_DIR}"',
      'fi',
    ].join('\n');

    project.addBuildPhase([], 'PBXShellScriptBuildPhase', phaseName, null, {
      shellPath: '/bin/sh',
      shellScript,
      alwaysOutOfDate: true,
    });
    return mod;
  });
}


function withIosHighRefreshRate(config) {
  return withInfoPlist(config, (mod) => {
    mod.modResults.CADisableMinimumFrameDurationOnPhone = true;
    mod.modResults.UIStatusBarHidden = true;
    mod.modResults.UIViewControllerBasedStatusBarAppearance = true;
    return mod;
  });
}

module.exports = function withAaoPlayerConfig(config) {
  config = withSensorLandscape(config);
  config = withIosHighRefreshRate(config);
  config = withReleaseSigning(config);
  config = withBundledPackBuildPhase(config);
  return config;
};
