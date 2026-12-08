require 'json'

package = JSON.parse(File.read(File.join(__dir__, '..', 'package.json')))

Pod::Spec.new do |s|
  s.name             = 'AaoEngineBridge'
  s.version          = package['version']
  s.summary          = package['description']
  s.description      = package['description']
  s.license          = 'MIT'
  s.author           = 'AAO Player'
  s.homepage         = 'https://cnb.cool/AsterPicker/AAO-Player'
  s.platforms        = { :ios => '16.4' }
  s.swift_version    = '5.9'
  s.source           = { :git => 'https://cnb.cool/AsterPicker/AAO-Player.git', :tag => s.version.to_s }
  s.static_framework = true

  s.dependency 'ExpoModulesCore'

  s.frameworks          = 'AudioToolbox', 'AVFoundation', 'Metal', 'QuartzCore'
  s.source_files        = 'AaoEngineBridge/**/*.{h,m,swift}'
  s.vendored_frameworks = 'Frameworks/AaoEngine.xcframework'

  s.pod_target_xcconfig = {
    'DEFINES_MODULE' => 'YES',
  }
end
