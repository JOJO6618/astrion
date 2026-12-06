import fs from 'node:fs';
import path from 'node:path';

// Chromium's download service expects drive/UNC spelling rather than the
// extended-length spelling returned by Rust's Windows canonicalize.
export function chromiumDownloadPath(value) {
  if (/^\\\\\?\\[a-z]:\\/i.test(value)) return value.slice(4);
  if (value.startsWith('\\\\?\\UNC\\')) return '\\\\' + value.slice(8);
  return value;
}

export function createStagedDownload(directory, name) {
  const staging = fs.mkdtempSync(path.join(directory, '.astrion-download-'));
  // Give Chromium a fresh pathname. The final name is claimed only after the transfer.
  return { directory: staging, file: path.join(staging, name) };
}

export async function publishStagedDownload(file, directory, name) {
  const base = path.parse(name);
  let useCopy = false;
  for (let index = 0; index < 10000; index++) {
    const destination = path.join(directory, index ? `${base.name} (${index})${base.ext}` : name);
    try {
      if (!useCopy) {
        try {
          await fs.promises.link(file, destination);
          return destination;
        } catch (error) {
          if (!['ENOTSUP', 'EOPNOTSUPP', 'EXDEV', 'EPERM'].includes(error.code)) throw error;
          useCopy = true;
        }
      }
      await fs.promises.copyFile(file, destination, fs.constants.COPYFILE_EXCL);
      return destination;
    } catch (error) {
      if (error.code !== 'EEXIST') throw error;
    }
  }
  throw new Error('download_name_exhausted');
}
