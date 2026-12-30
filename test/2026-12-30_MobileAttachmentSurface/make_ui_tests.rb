# frozen_string_literal: true
require 'xcodeproj'
require 'fileutils'

name = 'AttachmentWindowTests'
path = File.expand_path("../../mobile/build/#{name}.xcodeproj", __dir__)
FileUtils.mkdir_p(File.dirname(path))
project = Xcodeproj::Project.new(path)
target = project.new_target(:ui_test_bundle, name, :ios, '17.4')
file = project.main_group.new_file(File.expand_path('AttachmentInteractions.swift', __dir__))
target.add_file_references([file])
target.build_configurations.each do |config|
  config.build_settings['SWIFT_VERSION'] = '5.0'
  config.build_settings['PRODUCT_BUNDLE_IDENTIFIER'] = 'com.cyjai.astrion.simulator.attachmentUITests'
  config.build_settings['GENERATE_INFOPLIST_FILE'] = 'YES'
  config.build_settings['SUPPORTED_PLATFORMS'] = 'iphonesimulator'
end
project.save
scheme = Xcodeproj::XCScheme.new
scheme.configure_with_targets(nil, target)
scheme.save_as(path, name)
