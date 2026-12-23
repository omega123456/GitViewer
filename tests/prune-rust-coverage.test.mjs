import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import process from 'node:process';
import { test } from 'node:test';
import { fileURLToPath, URL } from 'node:url';

const pruneScript = fileURLToPath(
  new URL('../scripts/prune-rust-coverage.mjs', import.meta.url),
);

const createArtifact = (root, artifactPath) => {
  const debugDirectory = path.join(
    root,
    'src-tauri/target/llvm-cov-target/debug',
  );
  const artifact = path.join(debugDirectory, artifactPath);
  mkdirSync(path.dirname(artifact), { recursive: true });
  writeFileSync(artifact, '');
  return artifact;
};

test('prunes every coverage binary across both Cargo layouts and keeps dependencies', (testContext) => {
  const root = mkdtempSync(path.join(tmpdir(), 'gitviewer-coverage-'));
  testContext.after(() => rmSync(root, { recursive: true, force: true }));

  const legacyTest = createArtifact(root, 'deps/integration-legacy');
  const packageTest = createArtifact(
    root,
    'build/gitviewer/test/out/integration-test.exe',
  );
  const application = createArtifact(
    root,
    'build/gitviewer/app/out/gitviewer.exe',
  );
  const dependency = createArtifact(root, 'deps/libserde.rlib');
  const objectFile = createArtifact(
    root,
    'build/gitviewer/test/out/integration-test.unit.rcgu.o',
  );
  const buildScript = createArtifact(
    root,
    'build/gitviewer/script/out/build_script_build.exe',
  );

  execFileSync(process.execPath, [pruneScript], { cwd: root });

  assert.equal(existsSync(legacyTest), false);
  assert.equal(existsSync(packageTest), false);
  assert.equal(existsSync(application), false);
  assert.equal(existsSync(dependency), true);
  assert.equal(existsSync(objectFile), true);
  assert.equal(existsSync(buildScript), true);
});
