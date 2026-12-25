const fs = require('node:fs');
const path = require('node:path');
const asar = require('@electron/asar');
const { rcedit } = require('rcedit');

const root = path.resolve(__dirname, '..');
const electronDist = path.dirname(require('electron'));
const outputRoot = path.join(root, 'dist');
const stage = path.join(outputRoot, 'FrameGen-Manager-Next');
const appStage = path.join(outputRoot, 'app-stage');
const version = require(path.join(root, 'package.json')).version;

async function main() {
  fs.rmSync(stage, { recursive: true, force: true });
  fs.rmSync(appStage, { recursive: true, force: true });
  fs.mkdirSync(outputRoot, { recursive: true });
  fs.cpSync(electronDist, stage, { recursive: true });

  const exe = path.join(stage, 'electron.exe');
  const targetExe = path.join(stage, 'FrameGen-Manager-Next.exe');
  await rcedit(exe, {
    icon: path.join(root, 'renderer', 'app.ico'),
    'version-string': {
      CompanyName: 'dev.framegen',
      FileDescription: 'FrameGen Manager-Next',
      ProductName: 'FrameGen Manager-Next',
      OriginalFilename: 'FrameGen-Manager-Next.exe',
    },
    'file-version': version,
    'product-version': version,
  });
  fs.renameSync(exe, targetExe);

  fs.rmSync(path.join(stage, 'resources', 'default_app.asar'), { force: true });
  pruneLocales(path.join(stage, 'locales'));

  fs.mkdirSync(appStage, { recursive: true });
  for (const name of ['main.js', 'main', 'preload.js', 'renderer', 'native']) {
    fs.cpSync(path.join(root, name), path.join(appStage, name), { recursive: true });
  }
  const feedbackKey = path.join(root, 'feedback.local.json');
  if (fs.existsSync(feedbackKey)) {
    fs.cpSync(feedbackKey, path.join(appStage, 'feedback.local.json'));
  }
  fs.writeFileSync(
    path.join(appStage, 'package.json'),
    JSON.stringify(
      {
        name: 'framegen-manager-next',
        productName: 'FrameGen Manager-Next',
        version,
        main: 'main.js',
      },
      null,
      2,
    ),
  );
  await asar.createPackageWithOptions(appStage, path.join(stage, 'resources', 'app.asar'), {
    unpackDir: 'native',
  });
  const unpackedNative = path.join(stage, 'resources', 'app.asar.unpacked', 'native', 'fgm_node.node');
  if (!fs.existsSync(unpackedNative)) {
    throw new Error(`Expected unpacked native addon at ${unpackedNative}`);
  }
  fs.rmSync(appStage, { recursive: true, force: true });

  for (const name of ['packs', 'licenses']) {
    const source = path.join(root, '..', name);
    if (fs.existsSync(source)) {
      fs.cpSync(source, path.join(stage, name), { recursive: true });
    }
  }
  const payloads = path.join(root, '..', 'assets', 'packs');
  const payloadDirs = fs.existsSync(payloads)
    ? fs.readdirSync(payloads, { withFileTypes: true }).filter((entry) => entry.isDirectory())
    : [];
  if (!payloadDirs.length) {
    throw new Error(`Bundled pack payloads missing at ${payloads}; run build/generate-packs.ps1 first.`);
  }
  fs.mkdirSync(path.join(stage, 'packs'), { recursive: true });
  fs.cpSync(payloads, path.join(stage, 'packs'), {
    recursive: true,
    filter: (source) => path.basename(source) !== 'pack.json',
  });

  const size = directorySize(stage);
  console.log(`portable folder: ${stage}`);
  console.log(`unpacked size: ${(size / 1024 / 1024).toFixed(1)} MB`);
}

function pruneLocales(directory) {
  if (!fs.existsSync(directory)) return;
  const keep = new Set(['en-US.pak', 'zh-CN.pak']);
  for (const entry of fs.readdirSync(directory)) {
    if (!keep.has(entry)) fs.rmSync(path.join(directory, entry), { force: true });
  }
}

function directorySize(directory) {
  let total = 0;
  for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
    const full = path.join(directory, entry.name);
    total += entry.isDirectory() ? directorySize(full) : fs.statSync(full).size;
  }
  return total;
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
