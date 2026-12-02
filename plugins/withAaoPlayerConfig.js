const { withAndroidManifest, withAppBuildGradle } = require('expo/config-plugins');

/**
 * AAO Player Expo Config Plugin:
 * 1. Locks Android MainActivity to `sensorLandscape` (both left & right 180° auto-flip,
 *    compatible with phones & tablets, per ADR-0001).
 * 2. Configures Android release signing: uses `AAO_RELEASE_STORE_FILE` env keystore when
 *    provided in CI, and falls back to the debug signing config in M0 so Release APKs
 *    produced without formal release credentials remain directly installable on device.
 */
function withSensorLandscape(config) {
  return withAndroidManifest(config, (mod) => {
    const manifest = mod.modResults;
    const applications = manifest.manifest.application ?? [];
    for (const app of applications) {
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

module.exports = function withAaoPlayerConfig(config) {
  config = withSensorLandscape(config);
  config = withReleaseSigning(config);
  return config;
};
