import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  rmSync,
  utimesSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import process from 'node:process';
import { test } from 'node:test';
import { fileURLToPath, URL } from 'node:url';
import { subDays } from 'date-fns';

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

test('prunes stale integration binaries across both Cargo layouts', (testContext) => {
  const root = mkdtempSync(path.join(tmpdir(), 'gitviewer-coverage-'));
  testContext.after(() => rmSync(root, { recursive: true, force: true }));

  const legacyTest = createArtifact(root, 'deps/integration-legacy');
  const staleTest = createArtifact(
    root,
    'build/gitviewer/stale/out/integration-stale.exe',
  );
  const previousDay = subDays(new Date(), 1);
  utimesSync(legacyTest, previousDay, previousDay);
  utimesSync(staleTest, previousDay, previousDay);

  const currentTest = createArtifact(
    root,
    'build/gitviewer/current/out/integration-current.exe',
  );
  const application = createArtifact(
    root,
    'build/gitviewer/app/out/gitviewer.exe',
  );
  const buildScript = createArtifact(
    root,
    'build/gitviewer/script/out/build_script_build.exe',
  );

  execFileSync(process.execPath, [pruneScript], { cwd: root });

  assert.equal(existsSync(legacyTest), false);
  assert.equal(existsSync(staleTest), false);
  assert.equal(existsSync(currentTest), true);
  assert.equal(existsSync(application), true);
  assert.equal(existsSync(buildScript), true);
});
