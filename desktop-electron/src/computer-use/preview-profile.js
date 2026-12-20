import path from 'node:path';

export const previewName = 'Astrion Computer Use';
export const previewBundle = 'com.astrion.computeruse';

// Normal launches use the desktop profile and run-data settings unchanged.
// Only an explicit test root isolates the shell, gateway and Rust store.
export function previewEnvironment(root) {
  if (root === undefined) return {};
  if (!path.isAbsolute(root)) throw new Error('Expected an absolute preview directory');
  const profile = path.join(root, 'profile');
  const data = path.join(root, 'data');
  return {
    ASTRION_ELECTRON_USER_DATA: profile,
    ASTRION_DESKTOP_DATA_ROOT: data,
    ASTRION_DATA_ROOT: data,
    ASTRION_DESKTOP_SETTINGS_FILE: path.join(root, 'rundata_settings.json'),
    ASTRION_QUICK_SETTINGS_FILE: path.join(profile, 'quick-entry.json'),
    ASTRION_QUICK_DISCOVERY_FILE: path.join(profile, 'quick-entry-gateway.json'),
    DATA_DIR: path.join(data, 'host/data'),
    LOGS_DIR: path.join(data, 'host/logs'),
    DEPLOY_CONFIG_DIR: path.join(data, 'config'),
    HOST_WORKSPACES_FILE: path.join(data, 'config/host_workspaces.json')
  };
}
