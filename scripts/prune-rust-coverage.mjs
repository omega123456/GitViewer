import { existsSync, readdirSync, rmSync } from 'node:fs';
import path from 'node:path';

const debugDirectory = path.join(
  'src-tauri',
  'target',
  'llvm-cov-target',
  'debug',
);
const dependenciesDirectory = path.join(debugDirectory, 'deps');
const packageBuildDirectory = path.join(debugDirectory, 'build', 'gitviewer');
const applicationNames = ['gitviewer', 'gitviewer.exe'];
const integrationPrefix = 'integration-';

const isExecutable = (name) => !name.includes('.') || name.endsWith('.exe');

const isIntegrationBinary = (name) =>
  name.startsWith(integrationPrefix) && isExecutable(name);

const isPackageBinary = (name) =>
  applicationNames.includes(name) || isIntegrationBinary(name);

const isLegacyBinary = (name) =>
  isExecutable(name) || /^(lib)?gitviewer_lib\.(dylib|so|dll)$/.test(name);

const entriesIn = (directory) =>
  existsSync(directory) ? readdirSync(directory, { withFileTypes: true }) : [];

const binariesIn = (directory, matchesName) =>
  entriesIn(directory)
    .filter((entry) => entry.isFile())
    .filter((entry) => matchesName(entry.name))
    .map((entry) => path.join(directory, entry.name));

const packageBinaries = () =>
  entriesIn(packageBuildDirectory)
    .filter((entry) => entry.isDirectory())
    .flatMap((entry) =>
      binariesIn(
        path.join(packageBuildDirectory, entry.name, 'out'),
        isPackageBinary,
      ),
    );

const pruneCoverageBinaries = () => {
  const legacyBinaries = binariesIn(dependenciesDirectory, isLegacyBinary);

  for (const binary of [...legacyBinaries, ...packageBinaries()]) {
    rmSync(binary, { force: true });
  }
};

pruneCoverageBinaries();
