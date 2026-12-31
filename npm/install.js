"use strict";

const { createHash } = require("node:crypto");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const { version: VERSION, repository } = require("./package.json");
const REPOSITORY = repository.url.replace(/^git\+/, "").replace(/\.git$/, "");

function platform(system = os.platform(), arch = os.arch()) {
  const osName = { linux: "linux", darwin: "darwin", win32: "windows" }[system];
  const archName = { x64: "amd64", arm64: "arm64" }[arch];
  if (!osName || !archName) {
    throw new Error(`pitaya has no build for ${system} ${arch}`);
  }
  return { os: osName, arch: archName };
}

function archiveName(version, target) {
  const ext = target.os === "windows" ? "zip" : "tar.gz";
  return `pitaya_${version}_${target.os}_${target.arch}.${ext}`;
}

function binaryName(target) {
  return target.os === "windows" ? "pitaya.exe" : "pitaya";
}

function unpackCommand(target, systemRoot = process.env.SystemRoot || "C:\\Windows") {
  return target.os === "windows" ? path.win32.join(systemRoot, "System32", "tar.exe") : "tar";
}

async function download(url, dest) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`download failed: ${response.status} ${url}`);
  fs.writeFileSync(dest, Buffer.from(await response.arrayBuffer()));
}

function checksum(file) {
  return createHash("sha256").update(fs.readFileSync(file)).digest("hex");
}

function expectedChecksum(text, name) {
  for (const line of text.split("\n")) {
    const [hash, file] = line.trim().split(/\s+/);
    if (file === name) return hash;
  }
  return "";
}

async function install(options = {}) {
  const version = options.version || process.env.PITAYA_VERSION || VERSION;
  const target = platform();
  const archive = archiveName(version, target);
  const base =
    options.base ||
    process.env.PITAYA_DOWNLOAD_BASE ||
    `${REPOSITORY}/releases/download/v${version}`;
  const dir = options.dir || path.join(__dirname, "vendor");
  const binary = path.join(dir, binaryName(target));
  if (fs.existsSync(binary) && !options.force) return binary;

  fs.mkdirSync(dir, { recursive: true });
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "pitaya-"));
  try {
    const archivePath = path.join(tmp, archive);
    const sumsPath = path.join(tmp, "checksums.txt");
    await download(`${base}/${archive}`, archivePath);
    await download(`${base}/checksums.txt`, sumsPath);
    const expected = expectedChecksum(fs.readFileSync(sumsPath, "utf8"), archive);
    if (!expected) throw new Error(`checksums.txt has no entry for ${archive}`);
    const actual = checksum(archivePath);
    if (actual !== expected) throw new Error("checksum mismatch");
    execFileSync(unpackCommand(target), ["-xf", archivePath, "-C", tmp]);
    const unpacked = path.join(tmp, binaryName(target));
    if (!fs.existsSync(unpacked)) {
      throw new Error(`archive does not contain ${binaryName(target)}`);
    }
    fs.copyFileSync(unpacked, binary);
    fs.chmodSync(binary, 0o755);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
  return binary;
}

if (require.main === module) {
  install().catch((error) => {
    console.error(error.message);
    process.exit(1);
  });
}

module.exports = { archiveName, binaryName, expectedChecksum, install, platform, unpackCommand };
