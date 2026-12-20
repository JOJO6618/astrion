import fs from 'node:fs/promises';
import path from 'node:path';

function within(root, value) {
  const relative = path.relative(root, value);
  return relative === '..' || relative.startsWith(`..${path.sep}`) || path.isAbsolute(relative)
    ? null : relative;
}

async function fileId(file) {
  // Windows file IDs can exceed Number.MAX_SAFE_INTEGER.
  const { dev, ino } = await fs.lstat(file, { bigint: true });
  if (!ino) throw new Error(`migration_missing_file_id: ${file}`);
  return `${dev}:${ino}`;
}

async function hardLink(original, alias) {
  await fs.link(original, alias);
  if (await fileId(original) !== await fileId(alias)) {
    throw new Error(`migration_hardlink_verification_failed: ${alias}`);
  }
}

// fs.cp visits entries in filesystem order. Defer aliases until all the ordinary
// files exist, and never ask fs.cp to follow a link into another directory.
export class MigrationLinks {
  #files = new Map();
  #hardLinks = [];
  #symbols = [];

  async defer(file, stat, destination) {
    if (stat.isSymbolicLink()) {
      this.#symbols.push({ file, destination, raw: await fs.readlink(file) });
      return true;
    }
    if (stat.isFile() && stat.nlink > 1) {
      const id = await fileId(file);
      const original = this.#files.get(id);
      if (original) {
        this.#hardLinks.push({ original, destination });
        return true;
      }
      this.#files.set(id, destination);
    }
    return false;
  }

  async restore(source, stage, target) {
    for (const { original, destination } of this.#hardLinks) {
      await hardLink(original, destination);
    }
    const extra = { files: 0, bytes: 0 };
    if (!this.#symbols.length) return extra;

    const canonical = await fs.realpath(source);
    const internalPath = (value) => within(source, value) ?? within(canonical, value);
    // Inspect the stage before adding any symbolic links. A fallback may only
    // hard-link a staged file, never the source or a file behind an external link.
    for (const link of this.#symbols) {
      const absolute = path.resolve(path.dirname(link.file), link.raw);
      const relative = internalPath(absolute);
      if (relative === null) {
        link.value = absolute;
        continue;
      }
      link.value = path.relative(path.dirname(link.destination), path.join(stage, relative)) || '.';
      if (process.platform !== 'win32') continue;

      let backing = relative;
      try {
        link.stat = await fs.lstat(path.join(stage, backing));
      } catch (error) {
        if (error.code !== 'ENOENT') throw error;
        // A chain can point at another deferred link. Resolve its final referent
        // only for Windows type selection and the permission fallback.
        backing = internalPath(await fs.realpath(link.file));
        if (backing === null) throw new Error(`migration_external_link_chain: ${link.file}`);
        link.stat = await fs.lstat(path.join(stage, backing));
      }
      link.backing = backing;
    }

    for (const { destination, value, backing, stat } of this.#symbols) {
      let expected = path.resolve(path.dirname(destination), value);
      try {
        await fs.symlink(value, destination, stat ? (stat.isDirectory() ? 'dir' : 'file') : undefined);
      } catch (error) {
        if (!stat || !['EPERM', 'EACCES'].includes(error.code)) throw error;
        if (stat.isFile()) {
          await hardLink(path.join(stage, backing), destination);
          // The source counter excludes symbolic links. A hard link is counted
          // as a regular file during verification, including its logical size.
          extra.files += 1;
          extra.bytes += stat.size;
          continue;
        }
        if (!stat.isDirectory()) throw error;
        // Junctions store an absolute path. The staging name disappears on rename.
        expected = path.join(target, backing);
        await fs.symlink(expected, destination, 'junction');
      }
      const actual = path.resolve(path.dirname(destination), await fs.readlink(destination));
      if (path.relative(expected, actual)) {
        throw new Error(`migration_symlink_verification_failed: ${destination}`);
      }
    }
    return extra;
  }
}
