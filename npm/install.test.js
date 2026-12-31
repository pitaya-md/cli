"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");
const { archiveName, expectedChecksum, platform, unpackCommand } = require("./install.js");

test("linux amd64 uses the release archive name", () => {
  assert.deepEqual(platform("linux", "x64"), { os: "linux", arch: "amd64" });
  assert.equal(
    archiveName("0.1.0-test.2", { os: "linux", arch: "amd64" }),
    "pitaya_0.1.0-test.2_linux_amd64.tar.gz",
  );
});

test("checksums name one archive", () => {
  const text = "abc  pitaya_0.1.0-test.2_linux_amd64.tar.gz\ndef  install.sh\n";
  assert.equal(expectedChecksum(text, "pitaya_0.1.0-test.2_linux_amd64.tar.gz"), "abc");
  assert.equal(expectedChecksum(text, "missing"), "");
});

test("windows unpacks with the tar of the system, which reads zip files", () => {
  assert.equal(
    unpackCommand({ os: "windows", arch: "amd64" }, "C:\\Windows"),
    "C:\\Windows\\System32\\tar.exe",
  );
  assert.equal(unpackCommand({ os: "linux", arch: "amd64" }), "tar");
});
