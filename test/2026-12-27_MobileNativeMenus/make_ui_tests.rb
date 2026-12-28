# Generate an isolated, simulator-only UI test runner outside Runner.xcodeproj.
require 'xcodeproj'
require 'fileutils'
root = File.expand_path('../../mobile/build/NativeMenuUITests.xcodeproj', __dir__)
FileUtils.mkdir_p(File.dirname(root))
project = Xcodeproj::Project.new(root)
target = project.new_target(:ui_test_bundle, 'NativeMenuUITests', :ios, '17.4')
['MenuInteractions.swift', '../2026-12-27_MobileGlassControls/GlassInteractions.swift',
 '../2026-12-28_MobileInput/ComposerEditing.swift'].each do |test|
  target.add_file_references([project.main_group.new_file(File.expand_path(test, __dir__))])
end
target.build_configurations.each do |config|
  config.build_settings['SWIFT_VERSION'] = '5.0'
  config.build_settings['PRODUCT_BUNDLE_IDENTIFIER'] = 'com.cyjai.astrion.simulator.menuTests'
  config.build_settings['GENERATE_INFOPLIST_FILE'] = 'YES'
  config.build_settings['SUPPORTED_PLATFORMS'] = 'iphonesimulator'
end
project.save
scheme = Xcodeproj::XCScheme.new
scheme.configure_with_targets(nil, target)
scheme.save_as(root, 'NativeMenuUITests')
