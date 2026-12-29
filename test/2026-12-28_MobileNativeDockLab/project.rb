# Create an independent XCUITest bundle in the caller's temporary directory.
require 'xcodeproj'

name, identifier = ARGV
path = File.join(Dir.pwd, "#{name}.xcodeproj")
project = Xcodeproj::Project.new(path)
target = project.new_target(:ui_test_bundle, name, :ios, '17.4')
target.add_file_references([project.main_group.new_file(File.expand_path('Gestures.swift'))])
target.build_configurations.each do |configuration|
  configuration.build_settings.merge!(
    'SWIFT_VERSION' => '5.0',
    'PRODUCT_BUNDLE_IDENTIFIER' => identifier,
    'GENERATE_INFOPLIST_FILE' => 'YES',
    'SUPPORTED_PLATFORMS' => 'iphonesimulator'
  )
end
project.save
scheme = Xcodeproj::XCScheme.new
scheme.configure_with_targets(nil, target)
scheme.save_as(path, name)
