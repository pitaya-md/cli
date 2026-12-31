#!/usr/bin/env node
"use strict";

const { spawnSync } = require("node:child_process");
const { install } = require("./install.js");

install()
  .then((binary) => {
    const result = spawnSync(binary, process.argv.slice(2), { stdio: "inherit" });
    if (result.error) {
      console.error(result.error.message);
      process.exit(1);
    }
    process.exit(result.status ?? 1);
  })
  .catch((error) => {
    console.error(error.message);
    process.exit(1);
  });
