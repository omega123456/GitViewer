import { existsSync, readdirSync, rmSync, statSync } from 'node:fs';
import path from 'node:path';
import { compareDesc } from 'date-fns';

const depsDir = path.join(
  'src-tauri',
  'target',
  'llvm-cov-target',
  'debug',
  'deps',
);

const isCoverageBinary = (name) =>
  !name.includes('.') ||
  name.endsWith('.exe') ||
  /^(lib)?gitviewer_lib\.(dylib|so|dll)$/.test(name);

const newestTestBinaryAmong = (binaries) =>
  binaries
    .filter((candidate) => path.basename(candidate).startsWith('integration-'))
    .sort((left, right) =>
      compareDesc(statSync(left).mtime, statSync(right).mtime),
    )[0];

const pruneForeignCoverageBinaries = () => {
  if (!existsSync(depsDir)) {
    return;
  }

  const binaries = readdirSync(depsDir)
    .filter(isCoverageBinary)
    .map((name) => path.join(depsDir, name))
    .filter((candidate) => statSync(candidate).isFile());
  const newestTestBinary = newestTestBinaryAmong(binaries);

  for (const candidate of binaries) {
    if (candidate !== newestTestBinary) {
      rmSync(candidate, { force: true });
    }
  }
};

pruneForeignCoverageBinaries();
