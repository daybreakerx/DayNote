import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SEMVER_RE =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?(?:\+([0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*))?$/;

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(scriptDir, "..");
const packagePath = path.join(rootDir, "package.json");
const tauriConfPath = path.join(rootDir, "src-tauri", "tauri.conf.json");
const cargoTomlPath = path.join(rootDir, "src-tauri", "Cargo.toml");

function fail(message) {
  console.error(`错误: ${message}`);
  console.error("用法: pnpm bump <version>（例如 pnpm bump 0.2.0 或 pnpm bump v0.2.0）");
  process.exit(1);
}

function detectEol(text) {
  return text.includes("\r\n") ? "\r\n" : "\n";
}

function stringifyJsonLike(text, data) {
  const eol = detectEol(text);
  return `${JSON.stringify(data, null, 2).replace(/\n/g, eol)}${eol}`;
}

function updateCargoPackageVersion(text, nextVersion) {
  const eol = detectEol(text);
  let inPackageSection = false;
  let previousVersion = null;
  let replaced = false;

  const lines = text.split(/\r?\n/).map((line) => {
    const headerMatch = line.trim().match(/^\[([^\]]+)\]/);
    if (headerMatch) {
      inPackageSection = headerMatch[1].trim() === "package";
      return line;
    }

    if (inPackageSection && !replaced) {
      const versionMatch = line.match(/^(\s*version\s*=\s*")([^"]*)(".*)$/);
      if (versionMatch) {
        previousVersion = versionMatch[2];
        replaced = true;
        return `${versionMatch[1]}${nextVersion}${versionMatch[3]}`;
      }
    }
    return line;
  });

  if (!replaced) {
    throw new Error("未在 src-tauri/Cargo.toml 的 [package] 段找到 version 字段");
  }

  return { text: lines.join(eol), previousVersion };
}

function main() {
  const rawInput = process.argv[2]?.trim();
  if (!rawInput) {
    fail("缺少版本号参数");
  }

  const nextVersion = rawInput.replace(/^v/i, "");
  if (!SEMVER_RE.test(nextVersion)) {
    fail(`无效的 SemVer 版本号: ${rawInput}`);
  }

  const packageText = fs.readFileSync(packagePath, "utf8");
  const tauriConfText = fs.readFileSync(tauriConfPath, "utf8");
  const cargoTomlText = fs.readFileSync(cargoTomlPath, "utf8");

  const packageJson = JSON.parse(packageText);
  const tauriConfJson = JSON.parse(tauriConfText);

  const oldPackageVersion = packageJson.version;
  const oldTauriConfVersion = tauriConfJson.version;

  packageJson.version = nextVersion;
  tauriConfJson.version = nextVersion;

  const cargoResult = updateCargoPackageVersion(cargoTomlText, nextVersion);
  const oldCargoVersion = cargoResult.previousVersion;

  const nextPackageText = stringifyJsonLike(packageText, packageJson);
  const nextTauriConfText = stringifyJsonLike(tauriConfText, tauriConfJson);

  fs.writeFileSync(packagePath, nextPackageText, "utf8");
  fs.writeFileSync(tauriConfPath, nextTauriConfText, "utf8");
  fs.writeFileSync(cargoTomlPath, cargoResult.text, "utf8");

  console.log(`版本已更新: ${oldPackageVersion} -> ${nextVersion}\n`);
  console.log("已修改文件:");
  console.log(`  - package.json (${oldPackageVersion} -> ${nextVersion})`);
  console.log(`  - src-tauri/tauri.conf.json (${oldTauriConfVersion} -> ${nextVersion})`);
  console.log(`  - src-tauri/Cargo.toml (${oldCargoVersion} -> ${nextVersion})\n`);
  console.log("下一步:");
  console.log("  git add package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml");
  console.log(`  git commit -m "chore: release v${nextVersion}"`);
  console.log(`  git tag v${nextVersion}`);
  console.log("  git push origin main --tags");
}

try {
  main();
} catch (error) {
  console.error(`错误: ${error instanceof Error ? error.message : String(error)}`);
  process.exit(1);
}
