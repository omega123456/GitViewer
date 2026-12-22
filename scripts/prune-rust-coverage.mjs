import { existsSync, readdirSync, rmSync, statSync } from 'node:fs';
import path from 'node:path';
import { compareDesc } from 'date-fns';

const debugDirectory = path.join(
  'src-tauri',
  'target',
  'llvm-cov-target',
  'debug',
);
const dependenciesDirectory = path.join(debugDirectory, 'deps');
const packageBuildDirectory = path.join(debugDirectory, 'build', 'gitviewer');
const integrationPrefix = 'integration-';

const isCoverageBinary = (name) =>
  !name.includes('.') ||
  name.endsWith('.exe') ||
  /^(lib)?gitviewer_lib\.(dylib|so|dll)$/.test(name);

const isIntegrationBinary = (name) =>
  name.startsWith(integrationPrefix) && isCoverageBinary(name);

const entriesIn = (directory) =>
  existsSync(directory) ? readdirSync(directory, { withFileTypes: true }) : [];

const binariesIn = (directory, matchesName) =>
  entriesIn(directory)
    .filter((entry) => entry.isFile())
    .filter((entry) => matchesName(entry.name))
    .map((entry) => path.join(directory, entry.name));

const packageIntegrationBinaries = () =>
  entriesIn(packageBuildDirectory)
    .filter((entry) => entry.isDirectory())
    .flatMap((entry) =>
      binariesIn(
        path.join(packageBuildDirectory, entry.name, 'out'),
        isIntegrationBinary,
      ),
    );

const newestTestBinaryAmong = (binaries) =>
  binaries
    .filter((candidate) => isIntegrationBinary(path.basename(candidate)))
    .sort((left, right) =>
      compareDesc(statSync(left).mtime, statSync(right).mtime),
    )[0];

const pruneForeignCoverageBinaries = () => {
  const legacyBinaries = binariesIn(dependenciesDirectory, isCoverageBinary);
  const binaries = [...legacyBinaries, ...packageIntegrationBinaries()];
  const newestTestBinary = newestTestBinaryAmong(binaries);

  for (const candidate of binaries) {
    if (candidate !== newestTestBinary) {
      rmSync(candidate, { force: true });
    }
  }
};

pruneForeignCoverageBinaries();
